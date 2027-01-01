//! `denial.triage` and `denial.draftAppeal`. Preparing an appeal from a claim is in `cases`.

use openrunic_agent_tools::{
    Error,
    testing::{self, RecordedApi},
    tools,
};
use serde_json::{Value, json};

use super::support::{OTHER_RECORD, RECORD, api, asked, fields, page, run, with};

/// What the tool makes of one claim that was denied.
async fn triaged(claim: Value) -> Value {
    let api = api([("/bff/v0/claims", page([claim]))]);
    let found = run(
        &tools::denial_triage(),
        testing::principal(),
        &api,
        json!({}),
    )
    .await;
    found.unwrap()["rows"][0].clone()
}

#[tokio::test]
async fn a_denied_claim_comes_with_its_kind_and_with_what_to_look_at() {
    let claim = json!({
        "id": RECORD,
        "status": "DENIED",
        "statusReason": "CO-16: The member id is missing.",
        "serviceDate": "2026-07-01"
    });
    let api = api([("/bff/v0/claims", page([claim]))]);
    let (from, to) = ("2026-01-01T00:00:00.000Z", "2026-02-01T00:00:00.000Z");
    let sent = json!({ "from": from, "to": to });
    let found = run(&tools::denial_triage(), testing::principal(), &api, sent).await;
    // The claim itself can be from long before the period.
    let request = format!(
        "GET /bff/v0/claims pageSize=20 leaveOutClosed=true status=DENIED from={from} to={to} \
         window=adjudicatedAt"
    );
    assert_eq!(asked(&api), [request]);
    assert_eq!(
        found.unwrap(),
        json!({
            "queryRan": format!("claim status=denied from={from} to={to} window=adjudicatedAt"),
            "total": 1,
            "shown": 1,
            "rows": [{
                "claim": {
                    "type": "Claim",
                    "id": RECORD,
                    "label": "CO-16",
                    "fields": [
                        { "name": "Status", "value": "DENIED" },
                        { "name": "Reason code", "value": "CO-16" },
                        { "name": "Service date", "value": "2026-07-01" }
                    ],
                    "source": {
                        "resourceType": "Claim",
                        "resourceId": RECORD,
                        "field": "statusReason"
                    }
                },
                "category": "missing-information",
                "evidence": [
                    { "resourceType": "Patient", "field": "coverage" },
                    { "resourceType": "Claim", "field": "attachments" }
                ]
            }]
        })
    );
}

/// Without a period there is nothing to say what it is a period of.
#[tokio::test]
async fn all_denied_claims_are_asked_for_without_saying_which_day_counts() {
    for (sent, period, window) in [
        (json!({}), "", ""),
        (
            json!({ "from": "2026-01-01T00:00:00.000Z" }),
            " from=2026-01-01T00:00:00.000Z",
            " window=adjudicatedAt",
        ),
        (
            json!({ "to": "2026-02-01T00:00:00.000Z" }),
            " to=2026-02-01T00:00:00.000Z",
            " window=adjudicatedAt",
        ),
    ] {
        let api = api([("/bff/v0/claims", page([]))]);
        let found = run(&tools::denial_triage(), testing::principal(), &api, sent).await;
        let request = format!(
            "GET /bff/v0/claims pageSize=20 leaveOutClosed=true status=DENIED{period}{window}"
        );
        assert_eq!(asked(&api), [request]);
        let query_ran = format!("claim status=denied{period}{window}");
        assert_eq!(found.unwrap()["queryRan"], query_ran);
    }
}

#[tokio::test]
async fn a_published_reason_has_a_kind_and_any_other_has_none() {
    let coding = "Encounter/documentation Claim/lines";
    let missing = "Patient/coverage Claim/attachments";
    let lines = "Claim/lines";
    for (code, category, evidence) in [
        ("CO-4", "coding-modifier", coding),
        ("CO-11", "coding-diagnosis", coding),
        ("CO-16", "missing-information", missing),
        ("CO-18", "duplicate", lines),
        ("CO-29", "timely-filing", "Claim/submittedAt"),
        ("CO-45", "contractual-adjustment", lines),
        ("CO-97", "bundling", lines),
        ("PR-1", "patient-deductible", lines),
        ("PR-2", "patient-coinsurance", lines),
        ("PR-3", "patient-copay", lines),
        // With the remark that goes with it.
        ("CO-16 N290", "missing-information", missing),
        ("CO-4A", "coding-modifier", coding),
        // Codes of their own, which only begin like one of those.
        ("CO-40", "uncategorised", lines),
        ("CO-160", "uncategorised", lines),
        ("PR-10", "uncategorised", lines),
        ("ZZ-999", "uncategorised", lines),
        ("16", "uncategorised", lines),
        ("", "uncategorised", lines),
    ] {
        let claim = json!({
            "id": RECORD, "status": "DENIED", "statusReason": code, "serviceDate": null,
        });
        let denial = triaged(claim).await;
        assert_eq!(denial["category"], category, "{code}");
        let rows = denial["evidence"].as_array().unwrap().iter();
        let rows = rows.map(|row| [&row["resourceType"], &row["field"]].map(|part| part.as_str()));
        let rows: Vec<_> = rows
            .map(|[kind, field]| [kind.unwrap(), field.unwrap()].join("/"))
            .collect();
        assert_eq!(rows.join(" "), evidence, "{code}");
    }
}

#[tokio::test]
async fn only_the_code_of_a_reason_is_shown_and_none_of_its_words() {
    let claim = json!({
        "id": RECORD, "status": "DENIED", "statusReason": null, "serviceDate": null,
    });
    for (reason, code) in [
        (
            json!("CO-97: Bundled into the visit of that day."),
            Some("CO-97"),
        ),
        (json!("PR-2"), Some("PR-2")),
        (json!("OA-B7 See the letter."), Some("OA-B7")),
        (Value::Null, None),
        (json!(""), None),
        (json!("Lost in the post"), None),
        (json!("co-16: in small letters"), None),
        (json!("CO-"), None),
        (json!("CO-CONTRACT ended"), None),
        (json!("Follow-up needed"), None),
    ] {
        let claim = with(claim.clone(), json!({ "statusReason": reason }));
        let denial = triaged(claim).await;
        assert_eq!(denial["claim"]["label"], code.unwrap_or("denied"));
        let code = format!("Reason code: {}", code.unwrap_or("not recorded"));
        let shown = ["Status: DENIED", &code, "Service date: not recorded"];
        assert_eq!(fields(&denial["claim"]), shown);
    }
    let day = with(claim, json!({ "serviceDate": "2026-07-01" }));
    let denial = triaged(day).await;
    assert_eq!(denial["category"], "uncategorised");
    assert_eq!(fields(&denial["claim"])[2], "Service date: 2026-07-01");
}

#[tokio::test]
async fn everything_that_was_denied_is_asked_for_when_nothing_is_said() {
    let api = RecordedApi::empty();
    let found = run(
        &tools::denial_triage(),
        testing::principal(),
        &api,
        json!({}),
    )
    .await;
    assert_eq!(
        asked(&api),
        ["GET /bff/v0/claims pageSize=20 leaveOutClosed=true status=DENIED"]
    );
    let nothing = json!({ "queryRan": "claim status=denied", "total": 0, "shown": 0, "rows": [] });
    assert_eq!(found.unwrap(), nothing);
}

#[tokio::test]
async fn denials_in_closed_accounts_are_counted_and_not_kept_quiet() {
    let list = with(page([]), json!({ "leftOut": 2 }));
    let api = api([("/bff/v0/claims", list)]);
    let found = run(
        &tools::denial_triage(),
        testing::principal(),
        &api,
        json!({}),
    )
    .await;
    assert_eq!(found.unwrap()["closedToThisPerson"], 2);
}

#[tokio::test]
async fn a_claim_list_that_looks_different_is_refused() {
    let api = api([("/bff/v0/claims", json!({ "claims": [] }))]);
    let found = run(
        &tools::denial_triage(),
        testing::principal(),
        &api,
        json!({}),
    )
    .await;
    let error = found.unwrap_err();
    assert_eq!(error.code(), "AGENT_TOOL_OUTPUT_INVALID");
    assert_eq!(
        error.to_string(),
        "denial.triage read a claim list the API described differently than expected."
    );
}

#[tokio::test]
async fn an_appeal_is_drafted_for_a_person_and_nothing_is_sent() {
    let api = RecordedApi::empty();
    let citations = json!([
        { "resourceType": "Encounter", "resourceId": OTHER_RECORD, "field": "note" },
        { "resourceType": "Claim", "resourceId": RECORD, "field": "lines" }
    ]);
    let sent = json!({
        "claimId": RECORD,
        "denialReasonCode": "CO-16",
        "citations": citations,
        "narrative": "The documentation supports the service billed."
    });
    let tool = tools::denial_draft_appeal();
    let draft = run(&tool, testing::principal(), &api, sent.clone()).await;
    assert_eq!(
        draft.unwrap(),
        json!({
            "status": "pending",
            "proposal": {
                "kind": "claim.appeal",
                "effect": [
                    { "label": "Claim", "value": RECORD },
                    { "label": "Denial reason", "value": "CO-16" },
                    { "label": "Cited rows", "value": "2" }
                ],
                "affects": [{ "type": "Claim", "id": RECORD }],
                "commit": {
                    "method": "POST",
                    "path": "/bff/v0/claims",
                    "body": {
                        "kind": "appeal",
                        "claimId": RECORD,
                        "denialReasonCode": "CO-16",
                        "status": "draft",
                        "narrative": "The documentation supports the service billed.",
                        "citations": citations
                    }
                },
                "derivedFromUntrusted": false
            }
        })
    );

    // An argument that rests on nothing is not made.
    let baseless = with(sent, json!({ "citations": [] }));
    let draft = run(&tool, testing::principal(), &api, baseless).await;
    assert!(matches!(draft, Err(Error::Arguments("denial.draftAppeal"))));
    assert_eq!(asked(&api), [""; 0]);
}
