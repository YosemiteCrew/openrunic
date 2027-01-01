//! Who may ask what: every route says it, and every route keeps to it.

use std::collections::BTreeSet;

use openrunic_api::testing;
use openrunic_api_core::{
    Permission, Route,
    axum::{body::Body, extract::Request},
    permission::{ROLES, ROLES_ARE_NOT_ENFORCED, of_roles},
    testing::Demo,
};
use serde_json::Value;

use crate::support::{OKAFOR, everything, routes_of, with_an_assistant};

#[tokio::test]
async fn every_route_refuses_whoever_has_not_signed_in_or_may_not_ask() {
    let mut routes = testing::routes().await.unwrap();
    // This one refuses patients whatever they ask for, and who holds every role is one of them too.
    // `openrunic-api-exchange` has a test of its own for it.
    let refuses_patients = |route: &Route| route.path().ends_with("/telehealth/{id}");
    routes.retain(|route| !refuses_patients(route));
    Demo::new(routes)
        .await
        .unwrap()
        .check_gates()
        .await
        .unwrap();
}

/// The routes that need no permission: who somebody is and may do, and what a program has to know about an
/// installation before anybody has signed in.
const NEEDS_NO_PERMISSION: [&str; 4] = [
    "GET /bff/v0/me 200",
    "GET /cds-services 200",
    "GET /fhir/.well-known/smart-configuration 200",
    "GET /fhir/metadata 200",
];

#[tokio::test]
async fn every_other_route_asks_for_a_permission() {
    let api = testing::start().await.unwrap();
    let everything = everything(&api, api.practice, OKAFOR).await;
    let everything = api.signed_in(everything);
    let routes = testing::routes().await.unwrap();
    let is_open = |route: &&Route| route.permissions().is_none_or(<[Permission]>::is_empty);
    let mut open = Vec::new();
    for route in routes.iter().filter(is_open) {
        let request = Request::builder().method(route.method()).uri(route.path());
        let answer = everything.send(request.body(Body::empty()).unwrap()).await;
        // Whatever else is asked for under `/fhir` is told that it is not served, whoever asks.
        if !(answer.status == 404 && answer.text().contains("does not serve")) {
            open.push(format!(
                "{} {} {}",
                route.method(),
                route.path(),
                answer.status
            ));
        }
    }
    open.sort();
    assert_eq!(open, NEEDS_NO_PERMISSION);
}

/// Which permission opens what. What stands behind `nothing` is open to whoever has signed in.
///
/// The tests above take what a route needs from the route itself. They cannot see that it asks for the wrong thing, so a
/// clerk who may read a chart because of one word would pass all of them. What is under `/fhir` is in a table of its own,
/// in `openrunic-api-fhir`.
const OPENS: &str = "
    appointment.read GET /appointments /appointments/{id} /portal/appointments /telehealth /telehealth/{id}
    appointment.write PATCH /appointments/{id} POST /appointments /appointments/{id}/telehealth
        /telehealth/{id}/end
    audit.read GET /audit /audit/verify /audit/{id}
    charge.read GET /charges /charges/{id}
    charge.write PATCH /charges/{id} POST /charges /charges/{id}/restore /charges/{id}/void
    claim.read GET /claims /claims/{id} /claims/{id}/history /claims/{id}/lines
    claim.write PATCH /claims/{id} POST /claims /claims/{id}/scrub /claims/{id}/status /claims/{id}/submit
    coverage.read GET /coverage /coverage/{id} /payers POST /coverage/{id}/eligibility
    coverage.write PATCH /coverage/{id} POST /coverage
    document.read GET /documents /documents/{id}
    document.write PATCH /documents/{id} POST /ccd/import /documents /documents/{id}/file /documents/{id}/reject
        /documents/{id}/supersede
    encounter.read GET /allergies /allergies/{id} /encounters /encounters/{id} /immunisations
        /immunisations/registry/pending /immunisations/{id} /medications/prescription-fills
        /medications/prescription-fills/{id} /medications/prescriptions /medications/prescriptions/{id}
        /medications/prescriptions/{id}/refills-remaining /medications/statements /medications/statements/{id}
        /notes /notes/{id} /notes/{id}/addenda /observations /observations/{id} /problems
        /problems/{id} POST /cds-services/{service} /immunisations/registry/message
    encounter.write PATCH /allergies/{id} /encounters/{id} /immunisations/{id} /medications/prescriptions/{id}
        /medications/statements/{id} /notes/{id} /observations/{id} /problems/{id} POST /allergies /encounters
        /encounters/{id}/sign /immunisations /immunisations/registry/acknowledge /medications/prescriptions
        /medications/prescriptions/{id}/cancel /medications/prescriptions/{id}/sign
        /medications/prescriptions/{id}/transmit /medications/screen /medications/statements /notes
        /notes/{id}/addenda /notes/{id}/cosign /notes/{id}/sign /observations /problems
    facility.all GET /quality/measures /quality/measures/{id}/report
    facility.read GET /facilities /facilities/{id}
    facility.write PATCH /facilities/{id} POST /facilities
    form.read GET /forms/definitions /forms/definitions/{id} /forms/submissions /forms/submissions/{id}
        /portal/forms
    form.write PATCH /forms/definitions/{id} /forms/submissions/{id} POST /forms/definitions
        /forms/definitions/{id}/publish /forms/definitions/{id}/retire /forms/submissions
        /forms/submissions/{id}/amend /forms/submissions/{id}/complete /forms/submissions/{id}/sign
    inventory.adjust POST /inventory/counts
    inventory.read GET /inventory/expiring /inventory/items /inventory/items/{id} /inventory/items/{id}/stock
        /inventory/lots /inventory/reorder
    inventory.write PATCH /inventory/items/{id} POST /inventory/administrations /inventory/dispenses
        /inventory/items /inventory/receipts /inventory/status-changes /inventory/wastages
    message.read GET /messages/threads /messages/threads/{id} /messages/threads/{id}/messages /portal/messages
    message.write PATCH /messages/threads/{id} POST /messages/threads /messages/threads/{id}/close
        /messages/threads/{id}/messages /messages/{id}/read /portal/messages/{id}/replies
    nothing GET /agent/tools /cds-services /me POST /agent/proposals/{id}/approve /agent/proposals/{id}/reject /agent/turns
    order.read GET /orders /orders/{id} /referrals /referrals/{id} /specimens /specimens/{id}
    order.write PATCH /orders/{id} /specimens/{id} POST /orders /orders/{id}/cancel /orders/{id}/sign
        /orders/{id}/transmit /referrals /referrals/{id}/accept /referrals/{id}/cancel /referrals/{id}/decline
        /referrals/{id}/report /referrals/{id}/schedule /referrals/{id}/seen /referrals/{id}/send /specimens
        /specimens/{id}/receive /specimens/{id}/reject
    patient.breakGlass POST /patients/{id}/break-glass
    patient.read GET /patients /patients/{id} /patients/{id}/ccd /portal/patient
    patient.write PATCH /patients/{id} POST /patients
    payment.read GET /collections/worklist /patients/{id}/balance /payments /payments/{id}
        /payments/{id}/allocations /portal/statements /remittances /remittances/{id} /remittances/{id}/lines
        /statements /statements/{id} /statements/{id}/lines
    payment.write PATCH /payments/{id} /remittances/{id} /statements/{id} POST /payments /payments/{id}/post
        /payments/{id}/refund /payments/{id}/void /remittances /remittances/{id}/parse /remittances/{id}/post
        /statements /statements/{id}/generate /statements/{id}/hold /statements/{id}/notice
        /statements/{id}/send /statements/{id}/write-off
    result.read GET /imaging/studies /imaging/studies/{id} /results /results/{id} /results/{id}/observations
    result.write PATCH /imaging/studies/{id} /results/{id} POST /imaging/studies /results /results/{id}/review
    role.read GET /role-assignments /roles /roles/{id} /users/{id}/roles
    role.write PATCH /roles/{id} POST /roles /users/{id}/roles
    task.read GET /admin/worklist /tasks /tasks/{id}
    task.write PATCH /tasks/{id} POST /tasks /tasks/{id}/cancel /tasks/{id}/complete
    telehealth.join POST /telehealth/{id}/join
    terminology.read GET /terminology /terminology/lookup /terminology/{id} /value-sets /value-sets/{id}
    terminology.write PATCH /terminology/{id} /value-sets/{id} POST /terminology /value-sets
    user.read GET /user-facilities /users /users/{id}
    user.write PATCH /users/{id} POST /users
    encounter.read,patient.read GET /patients/{id}/growth
    patient.read,encounter.read,document.read,result.read GET /portal/health-record
    patient.read,appointment.read,message.read,payment.read GET /portal/home
";

#[tokio::test]
async fn a_route_needs_the_permission_for_what_it_is_about() {
    let mut expected = BTreeSet::new();
    let (mut permission, mut method) = ("", "");
    for word in OPENS.split_whitespace() {
        if word.starts_with('/') {
            expected.insert(format!("{method} {word} needs {permission}"));
        } else if word.starts_with(char::is_uppercase) {
            method = word;
        } else {
            permission = word;
        }
    }
    let routes = routes_of(with_an_assistant).await;
    let routes = routes
        .iter()
        .filter(|route| !route.path().starts_with("/fhir"));
    let there: BTreeSet<_> = routes.map(what_it_needs).collect();
    let wrong: Vec<_> = there.symmetric_difference(&expected).collect();
    assert!(
        wrong.is_empty(),
        "only here or only in the table: {wrong:#?}"
    );
}

fn what_it_needs(route: &Route) -> String {
    let needed: Vec<_> = route
        .permissions()
        .into_iter()
        .flatten()
        .map(Permission::to_string)
        .collect();
    let needed = if needed.is_empty() {
        "nothing".to_owned()
    } else {
        needed.join(",")
    };
    let path = route.path();
    let path = path.strip_prefix("/bff/v0").unwrap_or(path);
    format!("{} {path} needs {needed}", route.method())
}

#[tokio::test]
async fn every_permission_opens_something() {
    let routes = testing::routes().await.unwrap();
    let asked: BTreeSet<_> = routes
        .iter()
        .filter_map(|route| route.permissions())
        .flatten()
        .collect();
    let there = of_roles(&ROLES);
    let unused: Vec<_> = there
        .iter()
        .filter(|permission| !asked.contains(permission))
        .collect();
    assert!(unused.is_empty(), "nothing asks for {unused:?}");
    assert_eq!(there.len(), asked.len());
}

#[tokio::test]
async fn whatever_is_about_roles_says_that_they_are_not_what_decides() {
    let api = testing::start().await.unwrap();
    let document: Value = api.stranger().get("/openapi.json").await.json().unwrap();
    let operations = document["paths"].as_object().unwrap().values();
    let operations = operations.flat_map(|methods| methods.as_object().unwrap().values());
    let about_roles = operations.filter(|operation| {
        let permission = operation["x-openrunic-permission"].as_str();
        permission.is_some_and(|permission| permission.starts_with("role."))
    });
    let mut count = 0;
    for operation in about_roles {
        let description = operation["description"].as_str().unwrap_or_default();
        assert!(
            description.contains(ROLES_ARE_NOT_ENFORCED),
            "{}",
            operation["operationId"]
        );
        count += 1;
    }
    assert!(count >= 6, "{count} operations are about roles");
}
