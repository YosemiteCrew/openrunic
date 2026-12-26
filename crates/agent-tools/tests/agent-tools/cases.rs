//! What a payer asks for, against what a case has: `authorisation.reviewEvidence`,
//! `priorauth.prepareFromCase` and `denial.prepareAppealFromCase`.

use std::sync::Arc;

use openrunic_agent_tools::{
    Error, Tool,
    testing::{self, RecordedApi},
    tools,
};
use serde_json::{Value, json};

use super::support::{OTHER_RECORD, RECORD, api, asked, effect, refusal, run, with, without};

/// Everything a payer can ask of a form.
const OF_A_FORM: [&str; 8] = [
    "payer",
    "memberId",
    "serviceCode",
    "diagnosisCodes",
    "requestedUnits",
    "startDate",
    "renderingProviderId",
    "justification",
];

fn form() -> Value {
    json!({
        "status": "DRAFT",
        "payer": { "system": "payer", "code": "PAYER-1", "display": "Example Health Plan" },
        "memberId": "M-1",
        "serviceCode": { "system": "CPT", "code": "97110" },
        "diagnosisCodes": [{ "system": "ICD-10-CM", "code": "M54.5" }],
        "requestedUnits": 12,
        "startDate": "2026-01-15",
        "renderingProviderId": OTHER_RECORD,
        "justification": "Conservative management has been documented for six weeks."
    })
}

fn claim() -> Value {
    json!({
        "id": OTHER_RECORD,
        "status": "DENIED",
        "denialReasonCode": "CO-16",
        "serviceDate": "2026-01-10",
        "totalCents": 15000,
        "narrative": "The record supports the service."
    })
}

/// An API with one form, one claim and a payer that asks for these.
fn payer(form: Value, claim: Value, wanted: &[&str]) -> Arc<RecordedApi> {
    let profile = json!({ "data": [{ "fields": wanted }, { "fields": ["neverRead"] }] });
    let answers = [
        (format!("/bff/v0/forms/{RECORD}"), form),
        (format!("/bff/v0/claims/{OTHER_RECORD}"), claim),
        ("/bff/v0/payer-profiles".to_owned(), profile),
    ];
    RecordedApi::new(move |request| {
        let answer = answers.iter().find(|(path, _)| *path == request.path);
        answer.map_or_else(
            || Err(refusal(request, 404)),
            |(_, answer)| Ok(answer.clone()),
        )
    })
}

fn profile() -> Value {
    json!({ "system": "payer", "code": "PAYER-1" })
}

fn a_form() -> Value {
    json!({ "caseId": RECORD, "caseType": "prior-authorisation", "payerProfile": profile() })
}

fn a_claim() -> Value {
    json!({ "caseId": OTHER_RECORD, "caseType": "denied-claim", "payerProfile": profile() })
}

async fn review(api: &Arc<RecordedApi>, cases: Value) -> Value {
    let tool = tools::authorisation_review_evidence();
    let sent = json!({ "cases": cases });
    run(&tool, testing::principal(), api, sent).await.unwrap()
}

#[tokio::test]
async fn a_form_is_compared_with_what_its_payer_asks_for() {
    let form = without(form(), &["justification"]);
    let api = payer(form, json!({}), &["memberId", "justification", "xRay"]);
    let reviewed = review(&api, json!([a_form()])).await;
    assert_eq!(
        asked(&api),
        [
            &format!("GET /bff/v0/forms/{RECORD}"),
            "GET /bff/v0/payer-profiles code=PAYER-1"
        ]
    );
    let missing = |field: &str, label: &str| {
        json!({
            "label": label,
            "field": field,
            "satisfied": false,
            "source": null,
            "reason": format!("Required field \"{field}\" is not present in the record")
        })
    };
    assert_eq!(
        reviewed,
        json!({
            "queryRan": "authorisation evidence review for 1 case(s)",
            "total": 1,
            "shown": 1,
            "reviews": [{
                "caseId": RECORD,
                "caseType": "prior-authorisation",
                "payerProfile": { "system": "payer", "code": "PAYER-1" },
                "missingRequirements": [
                    {
                        "label": "Member ID",
                        "field": "memberId",
                        "satisfied": true,
                        "source": {
                            "resourceType": "Form",
                            "resourceId": RECORD,
                            "field": "memberId"
                        }
                    },
                    missing("justification", "Clinical Justification"),
                    // Something this program has no words for goes by the payer's own.
                    missing("xRay", "xRay")
                ],
                "status": "draft",
                "preview": {
                    "kind": "prior-authorisation",
                    "payer": {
                        "system": "payer",
                        "code": "PAYER-1",
                        "display": "Example Health Plan"
                    },
                    "memberId": "M-1",
                    "serviceCode": { "system": "CPT", "code": "97110" },
                    "diagnosisCodes": [{ "system": "ICD-10-CM", "code": "M54.5" }],
                    "requestedUnits": 12,
                    "startDate": "2026-01-15",
                    "renderingProviderId": OTHER_RECORD,
                    "justification": null
                },
                "evidence": [{
                    "resourceType": "Form",
                    "resourceId": RECORD,
                    "field": "memberId",
                    "label": "Member ID"
                }]
            }]
        })
    );
}

#[tokio::test]
async fn everything_a_payer_can_ask_for_has_a_name_a_person_knows() {
    let of_a_claim = ["denialReasonCode", "serviceDate", "totalCents"];
    let api = payer(
        form(),
        claim(),
        &[OF_A_FORM.as_slice(), &of_a_claim].concat(),
    );
    let reviewed = review(&api, json!([a_form(), a_claim()])).await;
    let named = |case: usize| -> Vec<_> {
        let wanted = reviewed["reviews"][case]["missingRequirements"].as_array();
        let name = |wanted: &Value| {
            let name = wanted["label"].as_str().unwrap().to_owned();
            (name, wanted["satisfied"] == true)
        };
        wanted.unwrap().iter().map(name).collect()
    };
    let names = [
        "Payer",
        "Member ID",
        "Service Code",
        "Diagnosis Codes",
        "Requested Units",
        "Start Date",
        "Rendering Provider",
        "Clinical Justification",
        "Denial Reason Code",
        "Service Date",
        "Total Amount",
    ];
    // The first eight are on a form and the last three on a claim.
    let of = |on_a_form: bool| {
        let names = names.iter().enumerate();
        names.map(move |(place, name)| (name.to_string(), (place < 8) == on_a_form))
    };
    assert_eq!(named(0), of(true).collect::<Vec<_>>());
    assert_eq!(named(1), of(false).collect::<Vec<_>>());
}

#[tokio::test]
async fn several_cases_are_reviewed_in_the_order_they_were_given() {
    let api = payer(form(), claim(), &["totalCents"]);
    let reviewed = review(&api, json!([a_claim(), a_form()])).await;
    assert_eq!(
        reviewed["queryRan"],
        "authorisation evidence review for 2 case(s)"
    );
    assert_eq!(
        (&reviewed["total"], &reviewed["shown"]),
        (&json!(2), &json!(2))
    );
    let reviews = &reviewed["reviews"];
    assert_eq!(reviews[0]["caseType"], "denied-claim");
    assert_eq!(reviews[0]["evidence"][0]["resourceType"], "Claim");
    assert_eq!(
        reviews[0]["preview"],
        json!({
            "kind": "denial-appeal",
            "claimId": OTHER_RECORD,
            "denialReasonCode": "CO-16",
            "serviceDate": "2026-01-10",
            "totalCents": 15000,
            "narrative": "The record supports the service."
        })
    );
    assert_eq!(reviews[1]["caseType"], "prior-authorisation");
}

#[tokio::test]
async fn what_is_blank_is_not_there_for_any_of_the_three() {
    for (value, is_there) in [
        (json!("something"), true),
        (json!(0), true),
        (json!(false), true),
        (json!([""]), true),
        (json!({}), true),
        (json!(null), false),
        (json!(""), false),
        (json!(" \t\u{a0}\u{feff}\n"), false),
        (json!([]), false),
    ] {
        let note = json!({ "note": value });
        let api = payer(with(form(), note.clone()), with(claim(), note), &["note"]);
        let reviewed = review(&api, json!([a_form(), a_claim()])).await;
        let met = if is_there { 1 } else { 0 };
        for case in reviewed["reviews"].as_array().unwrap() {
            assert_eq!(
                case["missingRequirements"][0]["satisfied"], is_there,
                "{value}"
            );
            assert_eq!(case["evidence"].as_array().unwrap().len(), met, "{value}");
        }
        for (tool, sent) in preparations() {
            let draft = run(&tool, testing::principal(), &api, sent).await.unwrap();
            let line = format!("Requirements met: {met} of 1");
            assert!(effect(&draft).contains(&line), "{value}");
        }
    }
}

/// The API writes null for whatever nobody has filled in, at any depth.
#[tokio::test]
async fn a_case_that_is_hardly_filled_in_can_be_worked_on() {
    let form = json!({
        "status": null,
        "payer": { "system": "payer", "code": "PAYER-1", "display": null },
        "memberId": null,
        "serviceCode": null,
        "diagnosisCodes": [{ "system": "ICD-10-CM", "code": "M54.5", "display": null }],
        "requestedUnits": null,
        "startDate": null,
        "renderingProviderId": null,
        "justification": null
    });
    let claim = json!({
        "status": null,
        "denialReasonCode": null,
        "serviceDate": null,
        "totalCents": null,
        "narrative": null
    });
    let api = payer(form, claim, &["payer", "memberId", "narrative"]);
    let reviewed = review(&api, json!([a_form(), a_claim()])).await;
    assert_eq!(
        reviewed["reviews"][0]["preview"],
        json!({
            "kind": "prior-authorisation",
            "payer": { "system": "payer", "code": "PAYER-1" },
            "memberId": null,
            "serviceCode": null,
            "diagnosisCodes": [{ "system": "ICD-10-CM", "code": "M54.5" }],
            "requestedUnits": null,
            "startDate": null,
            "renderingProviderId": null,
            "justification": null
        })
    );
    for ((tool, sent), met) in preparations().into_iter().zip(["1 of 3", "0 of 3"]) {
        let draft = run(&tool, testing::principal(), &api, sent).await.unwrap();
        assert!(effect(&draft).contains(&format!("Requirements met: {met}")));
    }
}

#[tokio::test]
async fn a_case_stands_where_its_record_says_however_complete_it_is() {
    let form_statuses = [
        ("draft", "draft"),
        ("complete", "technically-complete"),
        ("READY", "technically-complete"),
        ("saved", "saved"),
        ("Submitted", "submitted"),
        ("approved", "payer-approved"),
        ("CERTIFIED", "payer-approved"),
        ("denied", "payer-denied"),
        ("pended", "payer-pended"),
        ("PENDING", "payer-pended"),
        ("modified", "payer-modified"),
        ("cancelled", "cancelled"),
        ("appeal-approved", "draft"),
        ("unknown-status", "draft"),
    ];
    let claim_statuses = [
        ("appeal-draft", "draft"),
        ("appeal-submitted", "submitted"),
        ("APPEAL-APPROVED", "payer-approved"),
        ("denied", "payer-denied"),
        ("Appeal-Denied", "payer-denied"),
        // Words that mean something on a form and nothing on a claim.
        ("submitted", "draft"),
        ("approved", "draft"),
        ("complete", "draft"),
        ("unknown-status", "draft"),
    ];
    let forms = form_statuses.map(|statuses| (a_form(), statuses));
    let claims = claim_statuses.map(|statuses| (a_claim(), statuses));
    for (case, (recorded, stands)) in forms.into_iter().chain(claims) {
        let status = json!({ "status": recorded });
        let api = payer(
            with(form(), status.clone()),
            with(claim(), status),
            &OF_A_FORM,
        );
        let reviewed = review(&api, json!([case])).await;
        assert_eq!(
            reviewed["reviews"][0]["status"], stands,
            "{case} {recorded}"
        );
    }
    // One that says nothing about itself is a draft.
    let api = payer(json!({}), json!({ "status": null }), &[]);
    let reviewed = review(&api, json!([a_form(), a_claim()])).await;
    for case in reviewed["reviews"].as_array().unwrap() {
        assert_eq!(case["status"], "draft");
        assert_eq!(case["missingRequirements"], json!([]));
    }
}

/// The two tools that prepare something from a case, and the case for each.
fn preparations() -> [(Tool, Value); 2] {
    [
        (
            tools::priorauth_prepare_from_case(),
            json!({ "formId": RECORD, "payerProfile": profile() }),
        ),
        (
            tools::denial_prepare_appeal_from_case(),
            json!({
                "claimId": OTHER_RECORD,
                "denialReasonCode": "CO-16",
                "payerProfile": profile()
            }),
        ),
    ]
}

#[tokio::test]
async fn a_packet_is_prepared_from_a_form_and_cites_every_field_of_it() {
    let [(tool, sent), _] = preparations();
    // Wherever the form stands, what is prepared from it is a new draft.
    for status in ["DRAFT", "SUBMITTED", "APPROVED", "CANCELLED"] {
        let form = with(form(), json!({ "status": status }));
        let api = payer(form.clone(), json!({}), &OF_A_FORM);
        let draft = run(&tool, testing::principal(), &api, sent.clone()).await;
        let citation = |field| json!({ "field": field, "reference": format!("Form/{RECORD}") });
        let citations = OF_A_FORM.map(citation);
        let body = with(
            form,
            json!({ "kind": "prior-authorisation", "status": "draft", "citations": citations }),
        );
        assert_eq!(
            draft.unwrap(),
            json!({
                "status": "pending",
                "proposal": {
                    "kind": "form.priorAuthorisation",
                    "effect": [
                        { "label": "Payer", "value": "Example Health Plan" },
                        { "label": "Service", "value": "97110" },
                        { "label": "Units requested", "value": "12" },
                        { "label": "Start date", "value": "2026-01-15" },
                        { "label": "Requirements met", "value": "8 of 8" },
                        { "label": "Missing", "value": "\u{2014}" }
                    ],
                    "affects": [{ "type": "Form", "id": RECORD }],
                    "commit": { "method": "POST", "path": "/bff/v0/forms", "body": body },
                    "derivedFromUntrusted": false
                }
            })
        );
    }
}

#[tokio::test]
async fn a_packet_from_an_empty_form_says_everything_it_lacks() {
    let [(tool, sent), _] = preparations();
    let api = payer(
        json!({}),
        json!({}),
        &["payer", "memberId", "justification"],
    );
    let draft = run(&tool, testing::principal(), &api, sent.clone())
        .await
        .unwrap();
    let lines = [
        "Payer: \u{2014}",
        "Service: \u{2014}",
        "Units requested: 0",
        "Start date: ",
        "Requirements met: 0 of 3",
        "Missing: payer, memberId, justification",
    ];
    assert_eq!(effect(&draft), lines);
    assert_eq!(
        draft["proposal"]["commit"]["body"],
        json!({
            "kind": "prior-authorisation",
            "status": "draft",
            "payer": { "system": "", "code": "", "display": "" },
            "memberId": "",
            "serviceCode": { "system": "", "code": "" },
            "diagnosisCodes": [],
            "requestedUnits": 0,
            "startDate": "",
            "renderingProviderId": "",
            "justification": "",
            "citations": []
        })
    );

    // A payer that goes by nothing but its code.
    for payer_without_name in [
        json!({ "system": "payer", "code": "PAYER-1" }),
        json!({ "system": "payer", "code": "PAYER-1", "display": "" }),
    ] {
        let api = payer(
            json!({ "payer": payer_without_name }),
            json!({}),
            &["payer", "x"],
        );
        let draft = run(&tool, testing::principal(), &api, sent.clone())
            .await
            .unwrap();
        assert_eq!(effect(&draft)[0], "Payer: PAYER-1");
        assert_eq!(
            effect(&draft)[4..],
            ["Requirements met: 1 of 2", "Missing: x"]
        );
    }
}

#[tokio::test]
async fn an_appeal_is_prepared_from_a_claim_and_says_what_it_lacks() {
    let [_, (tool, sent)] = preparations();
    let wanted = ["denialReasonCode", "serviceDate", "totalCents", "narrative"];
    let reference = format!("Claim/{OTHER_RECORD}");
    let citation = |field: &str| json!({ "field": field, "reference": reference });
    // Two things nobody has written down yet.
    let incomplete = with(
        claim(),
        json!({ "denialReasonCode": null, "narrative": null }),
    );
    for (claim, narrative, met, missing, cited) in [
        (
            claim(),
            "The record supports the service.",
            "4 of 4",
            "\u{2014}",
            wanted.as_slice(),
        ),
        (
            incomplete,
            "",
            "2 of 4",
            "denialReasonCode, narrative",
            &wanted[1..3],
        ),
    ] {
        let api = payer(json!({}), claim, &wanted);
        let draft = run(&tool, testing::principal(), &api, sent.clone()).await;
        assert_eq!(
            asked(&api),
            [
                &format!("GET /bff/v0/claims/{OTHER_RECORD}"),
                "GET /bff/v0/payer-profiles code=PAYER-1"
            ]
        );
        let citations: Vec<_> = cited.iter().map(|&field| citation(field)).collect();
        assert_eq!(
            draft.unwrap(),
            json!({
                "status": "pending",
                "proposal": {
                    "kind": "claim.appeal",
                    "effect": [
                        { "label": "Claim", "value": OTHER_RECORD },
                        // As the person gave it, whether or not the claim has one.
                        { "label": "Denial reason", "value": "CO-16" },
                        { "label": "Requirements met", "value": met },
                        { "label": "Missing", "value": missing }
                    ],
                    "affects": [{ "type": "Claim", "id": OTHER_RECORD }],
                    "commit": {
                        "method": "POST",
                        "path": "/bff/v0/claims",
                        "body": {
                            "kind": "appeal",
                            "claimId": OTHER_RECORD,
                            "denialReasonCode": "CO-16",
                            "status": "draft",
                            "narrative": narrative,
                            "citations": citations
                        }
                    },
                    "derivedFromUntrusted": false
                }
            })
        );
    }
}

#[tokio::test]
async fn an_appeal_starts_as_a_draft_however_far_an_earlier_one_got() {
    let [_, (tool, sent)] = preparations();
    for status in [
        "DENIED",
        "appeal-draft",
        "appeal-submitted",
        "appeal-approved",
        "appeal-denied",
    ] {
        let claim = with(claim(), json!({ "status": status }));
        let api = payer(json!({}), claim, &["narrative"]);
        let draft = run(&tool, testing::principal(), &api, sent.clone()).await;
        let body = &draft.unwrap()["proposal"]["commit"]["body"];
        assert_eq!(body["status"], "draft", "{status}");
    }
}

/// The three tools, each with a case, and what a message calls that case.
fn every_case() -> [(Tool, Value, &'static str); 4] {
    let [(packet, form), (appeal, claim)] = preparations();
    [
        (packet, form, "a form"),
        (appeal, claim, "a claim"),
        (
            tools::authorisation_review_evidence(),
            json!({ "cases": [a_form()] }),
            "a form",
        ),
        (
            tools::authorisation_review_evidence(),
            json!({ "cases": [a_claim()] }),
            "a claim",
        ),
    ]
}

#[tokio::test]
async fn a_payer_without_a_profile_is_named() {
    for (tool, sent, _) in every_case() {
        let api = api([
            ("/bff/v0/payer-profiles", json!({ "data": [] })),
            (
                "/bff/v0/forms/018f2b40-0000-7000-8000-000000000010",
                json!({}),
            ),
            (
                "/bff/v0/claims/018f2b40-0000-7000-8000-000000000011",
                json!({}),
            ),
        ]);
        let error = run(&tool, testing::principal(), &api, sent)
            .await
            .unwrap_err();
        assert_eq!(error.code(), "AGENT_TOOL_FAILED");
        assert!(!error.ends_turn());
        assert_eq!(error.to_string(), "Payer profile \"PAYER-1\" not found.");
    }
}

#[tokio::test]
async fn a_case_or_a_profile_that_looks_different_is_refused() {
    let strange = json!({ "diagnosisCodes": "M54.5", "serviceDate": 5 });
    for (tool, sent, what) in every_case() {
        let id = tool.definition.id;
        let api = payer(strange.clone(), strange.clone(), &[]);
        let error = run(&tool, testing::principal(), &api, sent.clone()).await;
        let error = error.unwrap_err();
        assert_eq!(error.code(), "AGENT_TOOL_OUTPUT_INVALID");
        assert_eq!(
            error.to_string(),
            format!("{id} read {what} the API described differently than expected.")
        );

        let api = RecordedApi::new(|_| Ok(json!({ "status": "DRAFT" })));
        let error = run(&tool, testing::principal(), &api, sent)
            .await
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("{id} read a payer profile the API described differently than expected.")
        );
    }
}

#[tokio::test]
async fn a_case_the_person_may_not_read_is_not_reviewed() {
    for (tool, sent, _) in every_case() {
        let api = RecordedApi::new(|request| Err(refusal(request, 403)));
        let reviewed = run(&tool, testing::principal(), &api, sent).await;
        assert!(matches!(reviewed, Err(Error::Refused { status: 403, .. })));
        // And its payer is not asked about.
        assert_eq!(asked(&api).len(), 1);
    }
}
