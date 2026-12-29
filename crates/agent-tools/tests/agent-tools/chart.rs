//! `chart.search`.

use openrunic_agent_tools::{
    Error, Principal,
    testing::{self, PATIENT, RecordedApi},
    tools,
};
use serde_json::{Value, json};

use super::support::{
    OTHER_PATIENT, OTHER_RECORD, RECORD, api, asked, clinician, fields, page, refusal, run, source,
    with, without, words,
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
        ["GET /bff/v0/patients pageSize=25 leaveOutClosed=true q=Patientsson"]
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
            "GET /bff/v0/patients pageSize=25 leaveOutClosed=true family=Patientsson given=Testina \
             birthDate=1985-04-02 active=false"
                .to_owned(),
            "patient family=Patientsson given=Testina birthDate=1985-04-02 active=false".to_owned(),
        ),
        (
            // The next ones come first. The API writes a status in capitals, and nobody else does.
            json!({ "resource": "appointment", "from": from, "to": to, "status": "booked" }),
            format!(
                "GET /bff/v0/appointments pageSize=25 leaveOutClosed=true from={from} to={to} status=BOOKED \
                 order=asc"
            ),
            format!("appointment from={from} to={to} status=booked order=asc"),
        ),
        (
            json!({ "resource": "appointment", "to": to }),
            format!("GET /bff/v0/appointments pageSize=25 leaveOutClosed=true to={to} order=desc"),
            format!("appointment to={to} order=desc"),
        ),
        // Whoever asks about visits wants to know of the last ones, and more than a page of them would hide those.
        (
            json!({ "resource": "encounter", "from": from, "to": to }),
            format!(
                "GET /bff/v0/encounters pageSize=25 leaveOutClosed=true from={from} to={to} order=desc"
            ),
            format!("encounter from={from} to={to} order=desc"),
        ),
        (
            json!({ "resource": "encounter" }),
            "GET /bff/v0/encounters pageSize=25 leaveOutClosed=true order=desc".to_owned(),
            "encounter order=desc".to_owned(),
        ),
    ] {
        let api = RecordedApi::empty();
        let found = run(&tools::chart_search(), testing::principal(), &api, sent).await;
        assert_eq!(asked(&api), [request]);
        let nothing = json!({ "queryRan": shown, "total": 0, "shown": 0, "rows": [] });
        assert_eq!(found.unwrap(), nothing);
    }
}

/// Nobody can open every chart. An answer that is without some of them must not look complete.
#[tokio::test]
async fn what_is_in_closed_charts_is_counted_and_not_kept_quiet() {
    for (left_out, said) in [(json!(3), json!(3)), (json!(0), Value::Null)] {
        let list = with(page([]), json!({ "leftOut": left_out }));
        let api = api([("/bff/v0/encounters", list)]);
        let sent = json!({ "resource": "encounter" });
        let found = run(&tools::chart_search(), testing::principal(), &api, sent).await;
        assert_eq!(found.unwrap()["closedToThisPerson"], said, "{left_out}");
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

fn appointment(patient: Value) -> Value {
    json!({
        "id": RECORD,
        "patientId": patient,
        "type": { "code": "FOLLOWUP", "display": "Follow up" },
        "status": "BOOKED",
        "start": "2026-09-01T09:00:00.000Z",
        "durationMinutes": 20
    })
}

/// "When was the last visit?" is asked about the chart on the screen. Nobody could tell from the answer that it was
/// somebody else's.
#[tokio::test]
async fn beside_an_open_chart_visits_and_appointments_are_those_of_its_patient() {
    let visit = json!({ "id": RECORD, "patientId": PATIENT, "class": "AMBULATORY" });
    for (kind, path, order, row) in [
        ("encounter", "/bff/v0/encounters", "desc", visit),
        (
            "appointment",
            "/bff/v0/appointments",
            "desc",
            appointment(json!(PATIENT)),
        ),
    ] {
        let api = api([(path, page([row]))]);
        let sent = json!({ "resource": kind });
        let found = run(&tools::chart_search(), clinician(), &api, sent).await;
        let found = found.unwrap();
        // The one question is enough: whose they are is known.
        let request =
            format!("GET {path} pageSize=25 leaveOutClosed=true order={order} patientId={PATIENT}");
        assert_eq!(asked(&api), [request]);
        assert_eq!(
            found["queryRan"],
            format!("{kind} of the open chart order={order}")
        );
        assert!(!found["rows"][0].to_string().contains("Patient\""));
    }
}

#[tokio::test]
async fn without_an_open_chart_every_record_says_whose_it_is() {
    let visit =
        |id: &str, patient: &str| json!({ "id": id, "patientId": patient, "class": "VIRTUAL" });
    let rows = [
        visit(RECORD, &PATIENT.to_string()),
        visit(OTHER_RECORD, OTHER_PATIENT),
        visit(OTHER_RECORD, &PATIENT.to_string()),
    ];
    for (role, theirs) in [
        ("clinician", "Patientsson, Testina"),
        ("biller", "MRN-0001"),
    ] {
        let api = api([
            ("/bff/v0/encounters", page(rows.clone())),
            ("/bff/v0/patients", page([testina()])),
        ]);
        let who = Principal {
            roles: words(&[role]),
            ..testing::principal()
        };
        let sent = json!({ "resource": "encounter" });
        let found = run(&tools::chart_search(), who, &api, sent).await.unwrap();
        let mut both = [PATIENT.to_string(), OTHER_PATIENT.to_owned()];
        both.sort();
        let request = format!(
            "GET /bff/v0/patients pageSize=25 leaveOutClosed=true ids={}",
            both.join(",")
        );
        assert_eq!(asked(&api)[1..], [request]);
        let rows = &found["rows"];
        // Whoever reads the answer sees nothing of a card but its label.
        assert_eq!(rows[0]["label"], format!("{theirs}: VIRTUAL"));
        assert!(fields(&rows[2]).contains(&format!("Patient: {theirs}")));
        assert_eq!(rows[1]["label"], "somebody at another site: VIRTUAL");
    }
}

#[tokio::test]
async fn appointments_with_somebody_are_found_by_name() {
    let colleague = |id: &str, given: &str, status: &str| json!({ "id": id, "givenName": given, "familyName": "Testberg", "status": status });
    let search = async |colleagues: Vec<Value>| {
        let api = api([
            ("/bff/v0/users", page(colleagues)),
            ("/bff/v0/appointments", page([appointment(Value::Null)])),
        ]);
        let sent = json!({ "resource": "appointment", "provider": "Testberg" });
        let found = run(&tools::chart_search(), testing::principal(), &api, sent).await;
        (found, asked(&api))
    };
    // What somebody did who has left can be looked up as well.
    let (found, asked) = search(vec![colleague(OTHER_RECORD, "Boris", "DEACTIVATED")]).await;
    let found = found.unwrap();
    assert_eq!(
        found["queryRan"],
        "appointment provider=Testberg order=desc"
    );
    assert_eq!(found["rows"][0]["type"], "Appointment");
    let of_them = format!("order=desc providerId={OTHER_RECORD}");
    let by_name = "GET /bff/v0/users isProvider=true pageSize=100 q=Testberg";
    assert_eq!(asked[0], by_name);
    assert!(asked[1].ends_with(&of_them), "{asked:?}");
    assert_eq!(asked.len(), 2);

    // Nobody can say which of two is meant but whoever asks.
    let two = vec![
        colleague(RECORD, "Boris", "ACTIVE"),
        colleague(OTHER_RECORD, "Exampla", "ACTIVE"),
    ];
    let (found, asked) = search(two).await;
    let found = found.unwrap();
    assert_eq!(
        (&found["queryRan"], &found["total"]),
        (&json!("provider=Testberg"), &json!(2))
    );
    assert_eq!(found["rows"][1]["label"], "Exampla Testberg");
    assert_eq!(
        source(&found["rows"][1]),
        format!("User/{OTHER_RECORD}/familyName")
    );
    assert_eq!(asked.len(), 1);

    let (found, asked) = search(Vec::new()).await;
    let error = found.unwrap_err();
    assert_eq!(error.code(), "AGENT_TOOL_FAILED");
    assert!(!error.ends_turn());
    assert_eq!(asked.len(), 1);
}

#[tokio::test]
async fn an_appointment_says_what_it_is_and_when() {
    // The time is held, and nobody has it yet.
    let api = api([("/bff/v0/appointments", page([appointment(Value::Null)]))]);
    let sent = json!({ "resource": "appointment" });
    let found = run(&tools::chart_search(), testing::principal(), &api, sent).await;
    assert_eq!(asked(&api).len(), 1);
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
        "patientId": PATIENT,
        "status": "COMPLETED",
        "class": "AMBULATORY",
        "startedAt": "2026-06-01T08:00:00.000Z"
    });
    let unknown = json!({ "id": OTHER_RECORD, "patientId": PATIENT });
    let api = api([("/bff/v0/encounters", page([known, unknown]))]);
    let sent = json!({ "resource": "encounter" });
    let found = run(&tools::chart_search(), clinician(), &api, sent).await;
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
        // Nobody has told it the number of a colleague.
        json!({ "resource": "appointment", "providerId": RECORD }),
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
