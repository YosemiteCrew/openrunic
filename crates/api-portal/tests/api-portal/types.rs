//! Everything that is sent and answered, as the apps and the server read and write it.

use openrunic_api_core::{
    openapi,
    testing::{Demo, there_and_back},
};
use openrunic_api_portal::{
    appointments::AppointmentsAnswer,
    forms::FormAnswer,
    health_record::HealthRecordAnswer,
    home::HomeAnswer,
    messages::{MessageAnswer, NewReply, ThreadAnswer},
    path,
    patient::PatientAnswer,
    routes,
    statements::StatementAnswer,
};
use openrunic_database::tables::registration::Patient;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::fill;

/// Reading an answer fails when the type does not hold everything that was sent.
#[tokio::test]
async fn the_apps_can_read_every_answer_of_the_demo_practice() {
    let demo = Demo::new(routes()).await.unwrap();
    let id = demo.id_of::<Patient>("mrn", "OR-100482").await.unwrap();
    let thread = fill(&demo, id).await;
    let own = demo.signed_in_as("patient-portal");
    own.get(path::PATIENT)
        .await
        .json::<PatientAnswer>()
        .unwrap();
    own.get(path::HOME).await.json::<HomeAnswer>().unwrap();
    let record = own.get(path::HEALTH_RECORD).await;
    record.json::<HealthRecordAnswer>().unwrap();
    let threads = own.get(path::MESSAGES).await;
    threads.json::<Vec<ThreadAnswer>>().unwrap();
    let appointments = own.get(path::APPOINTMENTS).await;
    appointments.json::<AppointmentsAnswer>().unwrap();
    own.get(path::FORMS)
        .await
        .json::<Vec<FormAnswer>>()
        .unwrap();
    let statements = own.get(path::STATEMENTS).await;
    statements.json::<Vec<StatementAnswer>>().unwrap();
    let reply = there_and_back::<NewReply>(&json!({ "body": "Thank you." })).unwrap();
    let said = own.post(&path::replies(thread.id), &reply).await;
    said.json::<MessageAnswer>().unwrap();
}

/// Reads an answer as an app does. Nothing that was sent may get lost.
fn read<T: DeserializeOwned + Serialize>(sent: &Value) {
    let answer: T = serde_json::from_value(sent.clone()).unwrap();
    assert_eq!(&json!(answer), sent);
}

/// The kinds of things that no practice has yet, because nobody can enter them.
#[test]
fn the_apps_can_read_what_the_portal_may_show_one_day() {
    let id = Uuid::now_v7();
    let amount = json!({ "amountMinor": 2_500, "currency": "EUR" });
    let form = json!({
        "id": id,
        "title": "Patient intake",
        "purpose": "",
        "dueOn": "2099-01-02",
        "status": "not-started",
        "questions": [
            { "id": "a", "prompt": "Which?", "kind": "single-choice", "options": ["This", "That"] },
            { "id": "b", "prompt": "Really?", "help": "Think of it.", "kind": "yes-no" },
            { "id": "c", "prompt": "Why?", "kind": "text" },
        ],
        "answers": {},
        "editable": true,
    });
    read::<FormAnswer>(&form);
    let statement = json!({
        "id": id,
        "reference": "2099-1",
        "issuedOn": "2099-01-02T03:04:05.678Z",
        "dueOn": "2099-02-01",
        "status": "due",
        "total": amount,
        "balance": amount,
        "lines": [{
            "id": "1",
            "description": "Visit",
            "code": "99213",
            "quantity": 1.5,
            "amount": amount,
        }],
        "detailsAvailable": true,
        "paymentAvailable": true,
    });
    read::<StatementAnswer>(&statement);
    let home = json!({
        "patient": { "id": id, "name": "Exampla Newcomer", "mrn": "T-1", "dateOfBirth": "1990-02-03" },
        "nextAppointment": {
            "id": id,
            "startsAt": "2099-01-02T03:04:05.678Z",
            "durationMinutes": 30,
            "reason": "Check-up",
            "clinician": "Dr. Example",
            "department": "Testville Clinic",
            "mode": "in-person",
            "location": "Room 4",
            "joinUrl": null,
            "directionsUrl": "https://maps.example.org/testville",
            "cancelled": false,
            "cancelledReason": null,
            "cancellationSupported": true,
            "rescheduleSupported": true,
        },
        "balance": { "outstanding": amount, "dueOn": "2099-02-01", "statementCount": 1 },
        "unreadMessages": 0,
        "actionItems": [{
            "id": "form",
            "title": "Fill in your form",
            "detail": "Before your visit",
            "href": "/forms",
            "actionLabel": "Begin",
        }],
        "appointmentRequestsSupported": true,
    });
    read::<HomeAnswer>(&home);
}

/// What a role may see of a chart follows from these, and a page that asks for one too few shows more than
/// it may.
#[test]
fn a_route_needs_what_it_is_about() {
    let routes = routes();
    let needs = routes.iter().map(|route| {
        let permissions = json!(route.permissions());
        format!("{} {} {permissions}", route.method(), route.path())
    });
    let expected = [
        r#"GET /bff/v0/portal/patient ["patient.read"]"#,
        r#"GET /bff/v0/portal/home ["patient.read","appointment.read","message.read","payment.read"]"#,
        r#"GET /bff/v0/portal/health-record ["patient.read","encounter.read","document.read","result.read"]"#,
        r#"GET /bff/v0/portal/messages ["message.read"]"#,
        r#"POST /bff/v0/portal/messages/{id}/replies ["message.write"]"#,
        r#"GET /bff/v0/portal/appointments ["appointment.read"]"#,
        r#"GET /bff/v0/portal/forms ["form.read"]"#,
        r#"GET /bff/v0/portal/statements ["payment.read"]"#,
    ];
    assert_eq!(needs.collect::<Vec<_>>(), expected);
}

#[tokio::test]
async fn the_routes_say_what_they_do_and_no_address_names_a_patient() {
    let document = openapi::document(&routes()).unwrap();
    let paths = document["paths"].as_object().unwrap();
    let mut found: Vec<&str> = paths.keys().map(String::as_str).collect();
    found.sort_unstable();
    let reply = path::replies("{id}");
    let mut expected = [
        path::PATIENT,
        path::HOME,
        path::HEALTH_RECORD,
        path::MESSAGES,
        &*reply,
        path::APPOINTMENTS,
        path::FORMS,
        path::STATEMENTS,
    ];
    expected.sort_unstable();
    assert_eq!(found, expected);
    for (address, methods) in paths {
        let (method, operation) = methods.as_object().unwrap().iter().next().unwrap();
        assert_eq!(method == "post", *address == reply);
        let refused = &operation["responses"]["403"]["description"];
        assert_eq!(refused, "This is not an enabled patient portal session.");
        assert_eq!(operation["tags"], json!(["patient portal"]));
    }
    let told = |path: &str, status: &str| -> Value {
        paths[path]["post"]["responses"][status]["description"].clone()
    };
    assert_eq!(told(&reply, "201"), "The sent message.");
    assert_eq!(told(&reply, "404"), "No such patient thread.");
    assert_eq!(told(&reply, "409"), "The patient thread is closed.");
    let demo = Demo::new(routes()).await.unwrap();
    demo.check_gates().await.unwrap();
}
