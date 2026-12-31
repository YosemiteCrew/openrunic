//! `audit.query`.

use openrunic_agent_tools::{
    testing::{self, RecordedApi},
    tools,
};
use serde_json::{Value, json};

use super::support::{RECORD, api, asked, page, run, with, without};

fn entry() -> Value {
    json!({
        "id": "evt-1",
        "seq": "4",
        "occurredAt": "2026-08-01T10:00:00.000Z",
        "actorId": "user-1",
        "actorType": "user",
        "action": "phi.read",
        "targetType": "Request",
        "outcome": "success"
    })
}

#[tokio::test]
async fn the_entries_come_with_the_query_that_found_them_and_with_no_conclusion() {
    // Where an entry stands in the trail is a number, until that is too long for one.
    let with_target = json!({ "seq": 5, "targetId": RECORD });
    let without_target = with(entry(), json!({ "targetId": null }));
    let rows = [entry(), with(entry(), with_target), without_target.clone()];
    let mut answer = page(rows.clone());
    answer["page"]["total"] = json!(1200);
    let api = api([("/bff/v0/audit-events", answer)]);
    let sent = json!({ "action": "phi.read" });
    let found = run(&tools::audit_query(), testing::principal(), &api, sent).await;
    assert_eq!(
        asked(&api),
        ["GET /bff/v0/audit-events pageSize=100 action=phi.read"]
    );
    // An entry that names no target says so.
    let rows = [&without_target, &rows[1], &without_target];
    assert_eq!(
        found.unwrap(),
        json!({ "queryRan": "action=phi.read", "rowCount": 1200, "rows": rows })
    );
}

#[tokio::test]
async fn every_term_is_passed_on_and_shown() {
    let (from, to) = ("2026-09-01T00:00:00.000Z", "2026-09-02T00:00:00.000Z");
    let terms = format!(
        "actorId={RECORD} action=phi.read targetType=Request outcome=failure from={from} to={to}"
    );
    let sent = json!({
        "to": to,
        "from": from,
        "outcome": "failure",
        "targetType": "Request",
        "action": "phi.read",
        "actorId": RECORD
    });
    for (sent, terms) in [(sent, terms), (json!({}), String::new())] {
        let api = RecordedApi::empty();
        let found = run(&tools::audit_query(), testing::principal(), &api, sent).await;
        let request = format!("GET /bff/v0/audit-events pageSize=100 {terms}");
        assert_eq!(asked(&api), [request.trim_end()]);
        assert_eq!(found.unwrap()["queryRan"], terms);
    }
}

#[tokio::test]
async fn an_audit_list_that_looks_different_is_refused() {
    let incomplete = page([without(entry(), &["actorId"])]);
    for answer in [json!({ "events": [] }), incomplete] {
        let api = api([("/bff/v0/audit-events", answer)]);
        let found = run(&tools::audit_query(), testing::principal(), &api, json!({})).await;
        let error = found.unwrap_err();
        assert_eq!(error.code(), "AGENT_TOOL_OUTPUT_INVALID");
        assert_eq!(
            error.to_string(),
            "audit.query read a list the API described differently than expected."
        );
    }
}

#[tokio::test]
async fn a_hundred_entries_are_the_most() {
    for (count, is_fine) in [(100, true), (101, false)] {
        let api = api([("/bff/v0/audit-events", page(vec![entry(); count]))]);
        let found = run(&tools::audit_query(), testing::principal(), &api, json!({})).await;
        assert_eq!(found.is_ok(), is_fine);
        if let Err(error) = found {
            assert_eq!(error.code(), "AGENT_SCOPE_DENIED");
        }
    }
}
