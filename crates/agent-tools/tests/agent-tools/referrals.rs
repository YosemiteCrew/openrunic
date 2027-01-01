//! `referrals.reviewPreparation`.

use std::sync::Arc;

use openrunic_agent_tools::{
    Error,
    testing::{self, PATIENT, RecordedApi, USER},
    tools,
};
use serde_json::{Value, json};

use super::support::{
    OTHER_PATIENT, OTHER_RECORD, RECORD, asked, clinician, refusal, run, with, without,
};

/// One that was sent, with everything but the report.
fn referral() -> Value {
    json!({
        "id": RECORD,
        "patientId": PATIENT,
        "referredById": USER,
        "status": "SENT",
        "priority": "URGENT",
        "receivingPractice": "Example Heart Clinic",
        "receivingNpi": "1234567893",
        "receivingPhone": null,
        "reasonCodes": ["I10"],
        "authorisationNumber": "AUTH-EXAMPLE",
        "sentAt": "2026-09-01T10:00:00.000Z",
        "scheduledFor": null,
        "seenAt": null,
        "reportReceivedAt": null,
        "reportDocumentId": null,
        "awaiting": "an appointment",
        "updatedAt": "2026-09-01T10:00:00.000Z"
    })
}

fn filed() -> Value {
    json!({ "id": OTHER_RECORD, "patientId": PATIENT, "status": "FILED" })
}

/// An API with a referral, and a document or the status it refuses one with.
fn api(referral: Value, document: Result<Value, u16>) -> Arc<RecordedApi> {
    RecordedApi::new(move |request| {
        if request.path.starts_with("/bff/v0/documents/") {
            document.clone().map_err(|status| refusal(request, status))
        } else {
            Ok(referral.clone())
        }
    })
}

async fn review(api: &Arc<RecordedApi>) -> Result<Value, Error> {
    let sent = json!({ "referralId": RECORD });
    run(
        &tools::referrals_review_preparation(),
        clinician(),
        api,
        sent,
    )
    .await
}

/// What is said about one thing a referral needs.
fn item(reviewed: &Value, name: &str) -> Value {
    let checklist = reviewed["checklist"].as_array().unwrap();
    let item = checklist.iter().find(|item| item["item"] == name);
    item.unwrap().clone()
}

#[tokio::test]
async fn a_referral_that_was_sent_is_said_to_be_sent_and_no_more() {
    let api = api(referral(), Err(404));
    let reviewed = review(&api).await.unwrap();
    // Twice, to be sure that it is still what it was.
    let request = format!("GET /bff/v0/referrals/{RECORD}");
    assert_eq!(asked(&api), [request.clone(), request]);
    let source =
        |field| json!({ "resourceType": "Referral", "resourceId": RECORD, "field": field });
    let not_yet = |fact, field| json!({ "fact": fact, "recorded": false, "at": null, "source": source(field) });
    let is_there = |item, field| json!({ "item": item, "state": "present", "reason": null, "source": source(field) });
    assert_eq!(
        reviewed,
        json!({
            "queryRan": format!("referral preparation for {RECORD}"),
            "referralId": RECORD,
            "patientId": PATIENT,
            "sourceVersion": "2026-09-01T10:00:00.000Z",
            "status": "SENT",
            "lifecycle": [
                {
                    "fact": "sent",
                    "recorded": true,
                    "at": "2026-09-01T10:00:00.000Z",
                    "source": source("sentAt")
                },
                not_yet("scheduled", "scheduledFor"),
                not_yet("seen", "seenAt"),
                not_yet("report-received", "reportReceivedAt"),
                not_yet("completed", "status")
            ],
            "checklist": [
                is_there("reason-codes", "reasonCodes"),
                is_there("receiving-contact", "receivingNpi"),
                is_there("authorisation-number", "authorisationNumber"),
                {
                    "item": "specialist-report",
                    "state": "missing",
                    "reason": "No report has been received.",
                    "source": null
                }
            ],
            "allPresent": false,
            "awaiting": "an appointment",
            "nextOwner": {
                "party": "receiving-practice",
                "staffId": null,
                "practice": "Example Heart Clinic",
                "source": source("receivingPractice")
            }
        })
    );
}

#[tokio::test]
async fn a_referral_is_completed_when_its_status_says_so_and_not_before() {
    let completed = |reviewed: &Value| reviewed["lifecycle"][4].clone();
    let at = "2026-09-10T10:00:00.000Z";
    let seen = with(
        referral(),
        json!({ "status": "SEEN", "seenAt": at, "reportReceivedAt": at }),
    );
    let reviewed = review(&api(seen, Err(404))).await.unwrap();
    assert_eq!(reviewed["lifecycle"][2]["at"], at);
    assert_eq!(reviewed["lifecycle"][3]["recorded"], true);
    assert_eq!(completed(&reviewed)["recorded"], false);

    let closed = with(
        referral(),
        json!({
            "status": "COMPLETED",
            "scheduledFor": at,
            "seenAt": at,
            "reportReceivedAt": at,
            "reportDocumentId": OTHER_RECORD,
            "awaiting": null
        }),
    );
    let reviewed = review(&api(closed, Ok(filed()))).await.unwrap();
    assert_eq!(reviewed["lifecycle"][1]["at"], at);
    // When that was is not on record, and the date of the report is not it.
    assert_eq!(completed(&reviewed)["recorded"], true);
    assert_eq!(completed(&reviewed)["at"], Value::Null);
    assert_eq!(reviewed["nextOwner"]["party"], "none");
    assert_eq!(reviewed["awaiting"], Value::Null);
    assert_eq!(reviewed["allPresent"], true);
}

#[tokio::test]
async fn what_a_referral_lacks_is_named_with_the_reason() {
    let bare = with(
        referral(),
        json!({
            "reasonCodes": [],
            "receivingNpi": null,
            "authorisationNumber": null
        }),
    );
    let reviewed = review(&api(bare, Err(404))).await.unwrap();
    assert_eq!(reviewed["allPresent"], false);
    for (name, reason, field) in [
        ("reason-codes", "No reason code is recorded.", "reasonCodes"),
        (
            "receiving-contact",
            "Neither an NPI nor a phone number is recorded for the receiving practice.",
            "receivingPhone",
        ),
        (
            "authorisation-number",
            "No authorisation number is recorded.",
            "authorisationNumber",
        ),
    ] {
        let item = item(&reviewed, name);
        assert_eq!(item["state"], "missing", "{name}");
        assert_eq!(item["reason"], reason, "{name}");
        assert_eq!(item["source"]["field"], field, "{name}");
    }
}

#[tokio::test]
async fn a_phone_number_is_a_way_to_reach_a_practice_too() {
    for (npi, phone, field) in [
        (Value::Null, json!("555-0100"), "receivingPhone"),
        (json!("1234567893"), json!("555-0100"), "receivingNpi"),
    ] {
        let referral = with(
            referral(),
            json!({ "receivingNpi": npi, "receivingPhone": phone }),
        );
        let reviewed = review(&api(referral, Err(404))).await.unwrap();
        let contact = item(&reviewed, "receiving-contact");
        assert_eq!(contact["state"], "present");
        assert_eq!(contact["reason"], Value::Null);
        assert_eq!(contact["source"]["field"], field);
    }
}

#[tokio::test]
async fn a_report_is_there_when_it_is_filed_in_this_chart_and_can_be_read() {
    let not_yours = "The report document cannot be read with your access.";
    let superseded = "The report document was superseded or entered in error.";
    let document = |status: &str| Ok(with(filed(), json!({ "status": status })));
    let of = |patient: Value| Ok(with(filed(), json!({ "patientId": patient })));
    for (document, state, reason, source) in [
        (Ok(filed()), "present", None, "Document"),
        (
            document("INBOX"),
            "missing",
            Some("The report is in the inbox and has not been filed."),
            "Document",
        ),
        (
            document("SUPERSEDED"),
            "missing",
            Some(superseded),
            "Document",
        ),
        (
            document("ENTERED_IN_ERROR"),
            "missing",
            Some(superseded),
            "Document",
        ),
        // That there is one and that the person may not see it are both said.
        (Err(403), "unavailable", Some(not_yours), "Referral"),
        (Err(404), "unavailable", Some(not_yours), "Referral"),
        (
            of(json!(OTHER_PATIENT)),
            "unavailable",
            Some(not_yours),
            "Referral",
        ),
        (of(Value::Null), "unavailable", Some(not_yours), "Referral"),
    ] {
        let referral = with(referral(), json!({ "reportDocumentId": OTHER_RECORD }));
        let api = api(referral, document);
        let reviewed = review(&api).await.unwrap();
        assert_eq!(
            asked(&api)[1],
            format!("GET /bff/v0/documents/{OTHER_RECORD}")
        );
        let (id, field) = match source {
            "Document" => (OTHER_RECORD, "status"),
            _ => (RECORD, "reportDocumentId"),
        };
        assert_eq!(
            item(&reviewed, "specialist-report"),
            json!({
                "item": "specialist-report",
                "state": state,
                "reason": reason,
                "source": { "resourceType": source, "resourceId": id, "field": field }
            })
        );
        assert_eq!(reviewed["allPresent"], state == "present");
    }

    // One that arrived and that nobody has filed is not there either.
    let received = with(
        referral(),
        json!({ "reportReceivedAt": "2026-09-10T10:00:00.000Z" }),
    );
    let reviewed = review(&api(received, Ok(filed()))).await.unwrap();
    let report = item(&reviewed, "specialist-report");
    assert_eq!(report["state"], "missing");
    assert_eq!(report["source"], Value::Null);
    assert_eq!(
        report["reason"],
        "A report was recorded as received but no document is filed against it."
    );
}

#[tokio::test]
async fn any_other_failure_is_not_made_into_an_answer() {
    let with_report = with(referral(), json!({ "reportDocumentId": OTHER_RECORD }));
    for status in [401, 500] {
        let reviewed = review(&api(with_report.clone(), Err(status))).await;
        assert!(matches!(reviewed, Err(Error::Refused { status: is, .. }) if is == status));
    }
    let nameless = without(with_report.clone(), &["receivingPractice"]);
    let not_an_id = with(referral(), json!({ "reportDocumentId": "../patients" }));
    for (api, what) in [
        (
            api(with_report, Ok(json!({ "id": OTHER_RECORD }))),
            "a document",
        ),
        (api(nameless, Ok(filed())), "a referral"),
        (api(not_an_id, Ok(filed())), "a referral"),
    ] {
        let error = review(&api).await.unwrap_err();
        assert_eq!(error.code(), "AGENT_TOOL_OUTPUT_INVALID");
        assert_eq!(
            error.to_string(),
            format!(
                "referrals.reviewPreparation read {what} the API described differently than \
                 expected."
            )
        );
    }
}

#[tokio::test]
async fn whose_turn_it_is_follows_from_the_status() {
    for (status, party) in [
        ("DRAFT", "referring-clinician"),
        ("DECLINED", "referring-clinician"),
        ("SENT", "receiving-practice"),
        ("ACCEPTED", "receiving-practice"),
        ("SCHEDULED", "receiving-practice"),
        ("SEEN", "receiving-practice"),
        ("COMPLETED", "none"),
        ("CANCELLED", "none"),
        ("ENTERED_IN_ERROR", "none"),
    ] {
        let referral = with(referral(), json!({ "status": status }));
        let reviewed = review(&api(referral, Err(404))).await.unwrap();
        assert_eq!(reviewed["status"], status);
        let (staff, practice, field) = match party {
            "referring-clinician" => (json!(USER), Value::Null, "referredById"),
            "none" => (Value::Null, Value::Null, "status"),
            _ => (
                Value::Null,
                json!("Example Heart Clinic"),
                "receivingPractice",
            ),
        };
        let source = json!({ "resourceType": "Referral", "resourceId": RECORD, "field": field });
        assert_eq!(
            reviewed["nextOwner"],
            json!({ "party": party, "staffId": staff, "practice": practice, "source": source }),
            "{status}"
        );
    }
}

#[tokio::test]
async fn a_referral_that_changed_in_between_is_not_described() {
    let changes_after = |count: usize| {
        let reads = std::sync::atomic::AtomicUsize::new(0);
        RecordedApi::new(move |request| {
            if request.path.starts_with("/bff/v0/documents/") {
                return Ok(filed());
            }
            let read = reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let version = if read < count { "10:00" } else { "10:01" };
            Ok(with(
                referral(),
                json!({
                    "reportDocumentId": OTHER_RECORD,
                    "updatedAt": format!("2026-09-12T{version}:00.000Z")
                }),
            ))
        })
    };
    let api = changes_after(1);
    let error = review(&api).await.unwrap_err();
    assert_eq!(error.code(), "AGENT_TOOL_FAILED");
    assert!(!error.ends_turn());
    assert_eq!(
        error.to_string(),
        "The referral changed while it was being read. Ask again for its current state."
    );
    let referral = format!("GET /bff/v0/referrals/{RECORD}");
    let document = format!("GET /bff/v0/documents/{OTHER_RECORD}");
    assert_eq!(asked(&api), [referral.clone(), document, referral]);

    // One that changes afterwards is described as it was, and says as of when.
    let reviewed = review(&changes_after(2)).await.unwrap();
    assert_eq!(reviewed["sourceVersion"], "2026-09-12T10:00:00.000Z");
}

#[tokio::test]
async fn a_referral_is_only_shown_while_its_chart_is_open() {
    let elsewhere = with(referral(), json!({ "patientId": OTHER_PATIENT }));
    let error = review(&api(elsewhere, Err(404))).await.unwrap_err();
    assert!(error.ends_turn());
    assert_eq!(error.code(), "AGENT_COMPARTMENT_VIOLATION");

    let api = api(referral(), Err(404));
    let sent = json!({ "referralId": RECORD });
    let tool = tools::referrals_review_preparation();
    let error = run(&tool, testing::principal(), &api, sent)
        .await
        .unwrap_err();
    assert!(error.ends_turn());
    assert_eq!(asked(&api), [""; 0]);
}
