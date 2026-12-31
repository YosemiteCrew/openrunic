//! What an app and the document about the routes rely on: who gets past a route, that what is written on
//! one side is what is read on the other, and that every route is where it is said to be.

use std::collections::BTreeSet;

use openrunic_api_core::{
    Page, openapi,
    testing::{query_there_and_back, there_and_back},
};
use openrunic_api_forms::{
    definitions::{
        DefinitionAnswer, DefinitionChange, DefinitionQuery, NewDefinition, Publication,
        Retirement, Seen,
    },
    path, routes,
    submissions::{
        Amendment, Completion, NewSubmission, Signature, SubmissionAnswer, SubmissionChange,
        SubmissionQuery,
    },
};
use serde_json::json;
use uuid::Uuid;

use crate::support::{practice, told, with};

#[tokio::test]
async fn nobody_gets_past_a_route_who_should_not() {
    practice().await.check_gates().await.unwrap();
}

/// What is sent, with every field there is.
#[test]
fn what_an_app_writes_is_what_the_server_reads() {
    let (id, at) = (Uuid::now_v7(), "2026-08-17T07:30:00.000Z");
    let manifest = json!({
        "definitionKey": "sleep-diary",
        "definitionVersion": 2,
        "fields": [
            { "fieldKey": "hours", "type": "quantity", "codeSystem": "http://loinc.org",
              "unit": "h", "repeating": true },
            { "fieldKey": "bed", "type": "code" },
            { "fieldKey": "dreams", "type": "text" },
            { "fieldKey": "naps", "type": "number" },
            { "fieldKey": "since", "type": "date" },
            { "fieldKey": "rested", "type": "boolean" },
        ],
    });
    let words = json!({
        "key": "sleep-diary",
        "title": "Sleep diary",
        "description": "How somebody slept.",
        "bindTo": "REFERRAL",
        "definition": { "fields": [] },
    });
    there_and_back::<DefinitionChange>(&words).unwrap();
    there_and_back::<DefinitionChange>(&json!({ "title": "Nights" })).unwrap();
    query_there_and_back::<Seen>("unchangedSince=2026-08-17T09:10:00.000Z").unwrap();
    let said = json!({
        "version": 2,
        "status": "PUBLISHED",
        "compiled": { "generator": "test" },
        "promotionManifest": manifest,
    });
    there_and_back::<NewDefinition>(&with(words, said)).unwrap();
    there_and_back::<Publication>(&json!({
        "formDefinitionId": id,
        "compiled": {},
        "promotionManifest": manifest,
        "publishedAt": at,
    }))
    .unwrap();
    there_and_back::<Retirement>(&json!({ "retiredAt": at })).unwrap();
    there_and_back::<NewSubmission>(&json!({
        "formDefinitionId": id,
        "patientId": id,
        "encounterId": id,
        "status": "COMPLETED",
        "values": { "hours": 8 },
        "completedByType": "RELATED_PERSON",
        "completedByUserId": id,
        "completedAt": at,
        "effectiveAt": at,
    }))
    .unwrap();
    there_and_back::<SubmissionChange>(&json!({
        "status": "ENTERED_IN_ERROR",
        "values": { "hours": 8 },
        "encounterId": id,
        "completedByType": "SYSTEM",
        "completedByUserId": id,
        "effectiveAt": at,
    }))
    .unwrap();
    let completion = json!({
        "completedAt": at,
        "completedByType": "USER",
        "completedByUserId": id,
    });
    there_and_back::<Completion>(&completion).unwrap();
    there_and_back::<Signature>(&json!({ "signedAt": at })).unwrap();
    there_and_back::<Amendment>(&json!({ "values": {}, "effectiveAt": at })).unwrap();
    // Most steps have nothing to say about them.
    there_and_back::<Retirement>(&json!({})).unwrap();
    there_and_back::<Completion>(&json!({})).unwrap();
    there_and_back::<Signature>(&json!({})).unwrap();

    let page = "page=2&pageSize=10&order=desc";
    query_there_and_back::<DefinitionQuery>(&format!(
        "{page}&key=sleep-diary&status=DRAFT&bindTo=ENCOUNTER&sort=createdAt"
    ))
    .unwrap();
    query_there_and_back::<SubmissionQuery>(&format!(
        "{page}&patientId={id}&encounterId={id}&formDefinitionId={id}&status=AMENDED&from={at}\
         &to={at}&sort=createdAt"
    ))
    .unwrap();
}

#[tokio::test]
async fn what_the_server_writes_is_what_an_app_reads() {
    let demo = practice().await;
    let clinician = demo.signed_in_as("clinician");
    let forms: Page<DefinitionAnswer> = told(&clinician.get(path::DEFINITIONS).await, 200);
    let form = clinician.get(&path::definition(forms[0].id)).await;
    assert_eq!(told::<DefinitionAnswer>(&form, 200), forms[0]);
    let filled_in: Page<SubmissionAnswer> = told(&clinician.get(path::SUBMISSIONS).await, 200);
    let one = clinician.get(&path::submission(filled_in[0].id)).await;
    assert_eq!(told::<SubmissionAnswer>(&one, 200), filled_in[0]);
}

#[test]
fn every_route_is_published_where_it_was() {
    let (definitions, submissions) = (path::DEFINITIONS.to_owned(), path::SUBMISSIONS.to_owned());
    let id = "{id}";
    let (read, write) = ("form.read", "form.write");
    let expected = [
        ("get", definitions.clone(), "listFormDefinitions", read),
        ("post", definitions, "createFormDefinition", write),
        ("get", path::definition(id), "readFormDefinition", read),
        ("patch", path::definition(id), "updateFormDefinition", write),
        (
            "post",
            path::publish_definition(id),
            "publishFormDefinition",
            write,
        ),
        (
            "post",
            path::retire_definition(id),
            "retireFormDefinition",
            write,
        ),
        ("get", submissions.clone(), "listFormSubmissions", read),
        ("post", submissions, "createFormSubmission", write),
        ("get", path::submission(id), "readFormSubmission", read),
        ("patch", path::submission(id), "updateFormSubmission", write),
        (
            "post",
            path::complete_submission(id),
            "completeFormSubmission",
            write,
        ),
        (
            "post",
            path::sign_submission(id),
            "signFormSubmission",
            write,
        ),
        (
            "post",
            path::amend_submission(id),
            "amendFormSubmission",
            write,
        ),
    ];
    let expected: BTreeSet<_> = expected
        .map(|(method, path, operation, permission)| {
            let [method, operation, permission] =
                [method, operation, permission].map(str::to_owned);
            [method, path, operation, permission]
        })
        .into();
    let document = openapi::document(&routes()).unwrap();
    let mut published = BTreeSet::new();
    for (path, operations) in document["paths"].as_object().unwrap() {
        for (method, operation) in operations.as_object().unwrap() {
            let said = |name: &str| operation[name].as_str().unwrap().to_owned();
            let (name, permission) = (said("operationId"), said("x-openrunic-permission"));
            published.insert([method.clone(), path.clone(), name, permission]);
        }
    }
    assert_eq!(published, expected);
}

/// It has no identifier in its address, so nobody would expect it otherwise.
#[test]
fn beginning_a_form_says_that_there_can_be_no_such_patient() {
    let document = openapi::document(&routes()).unwrap();
    let answers = &document["paths"][path::SUBMISSIONS]["post"]["responses"];
    assert_eq!(answers["404"]["description"], "No such patient.");
}

/// Each of them can come too late, so whoever calls one has to know what it answers then.
#[test]
fn every_step_says_that_a_row_can_be_past_it() {
    let document = openapi::document(&routes()).unwrap();
    let id = "{id}";
    for step in [
        path::publish_definition(id),
        path::retire_definition(id),
        path::complete_submission(id),
        path::sign_submission(id),
        path::amend_submission(id),
    ] {
        let late = &document["paths"][&step]["post"]["responses"]["409"]["description"];
        let late = late.as_str().unwrap();
        let expected = "The record is not in a state that allows this";
        assert!(late.starts_with(expected), "{step}: {late}");
    }
}
