//! The tools that only put together what they are given: `priorauth.assemblePacket`,
//! `forms.draftDefinition`, `inbox.classify`, `messages.draftReply` and
//! `documents.extractCandidates`.

use openrunic_agent_tools::{Error, Request, Tool, testing::RecordedApi, tools};
use serde_json::{Value, json};

use super::support::{OTHER_RECORD, RECORD, asked, clinician, effect, run, with, without};

/// What a tool drafts, for a clinician with a chart open. It asks nobody for anything.
async fn draft(tool: &Tool, sent: Value) -> Result<Value, Error> {
    let api = RecordedApi::empty();
    let draft = run(tool, clinician(), &api, sent).await;
    assert_eq!(asked(&api), [""; 0]);
    draft
}

async fn assert_refused(tool: Tool, sent: Value, changes: &[Value]) {
    for change in changes {
        let refused = draft(&tool, with(sent.clone(), change.clone())).await;
        let id = tool.definition.id;
        assert!(
            matches!(refused, Err(Error::Arguments(by)) if by == id),
            "{id} {change}"
        );
    }
}

fn packet() -> Value {
    json!({
        "payer": { "system": "payer", "code": "PAYER-1", "display": "Example Health Plan" },
        "memberId": "M-1",
        "serviceCode": { "system": "CPT", "code": "97110" },
        "diagnosisCodes": [{ "system": "ICD-10-CM", "code": "M54.5" }],
        "requestedUnits": 12,
        "startDate": "2026-09-01",
        "renderingProviderId": OTHER_RECORD,
        "justification": "Conservative management has been documented for six weeks."
    })
}

#[tokio::test]
async fn a_packet_holds_the_coded_values_it_was_given() {
    let tool = tools::priorauth_assemble_packet();
    let kind = json!({ "kind": "prior-authorisation", "status": "draft" });
    let body = with(packet(), kind);
    assert_eq!(
        draft(&tool, packet()).await.unwrap(),
        json!({
            "status": "pending",
            "proposal": {
                "kind": "form.priorAuthorisation",
                "effect": [
                    { "label": "Payer", "value": "Example Health Plan" },
                    { "label": "Service", "value": "97110" },
                    { "label": "Units requested", "value": "12" },
                    { "label": "Start date", "value": "2026-09-01" }
                ],
                "affects": [],
                "commit": { "method": "POST", "path": "/bff/v0/forms", "body": body },
                "derivedFromUntrusted": false
            }
        })
    );

    let nameless = json!({ "payer": { "system": "payer", "code": "PAYER-2" } });
    let nameless = draft(&tool, with(packet(), nameless)).await.unwrap();
    assert_eq!(effect(&nameless)[0], "Payer: PAYER-2");
}

#[tokio::test]
async fn a_packet_for_a_day_that_does_not_exist_is_refused() {
    let wrong = [
        json!({ "startDate": "2025-02-29" }),
        json!({ "diagnosisCodes": [] }),
    ];
    assert_refused(tools::priorauth_assemble_packet(), packet(), &wrong).await;
}

#[tokio::test]
async fn a_form_is_drafted_for_an_administrator() {
    let fields = json!([
        { "key": "arrivedAt", "label": "Arrived at", "type": "date", "required": true },
        {
            "key": "transport",
            "label": "How did you travel?",
            "type": "choice",
            "required": false,
            "options": ["Walked", "Drove"]
        },
        { "key": "note", "label": "Anything else?", "type": "longText", "required": false }
    ]);
    let sent = json!({
        "title": "Intake",
        "purpose": "Collect arrival details at the desk.",
        "fields": fields
    });
    let tool = tools::forms_draft_definition();
    assert_eq!(
        draft(&tool, sent).await.unwrap(),
        json!({
            "status": "pending",
            "proposal": {
                "kind": "form.definition",
                "effect": [
                    { "label": "Title", "value": "Intake" },
                    { "label": "Fields", "value": "3" },
                    { "label": "Required fields", "value": "1" }
                ],
                "affects": [],
                "commit": {
                    "method": "POST",
                    "path": "/bff/v0/forms",
                    "body": {
                        "kind": "definition",
                        "status": "draft",
                        "title": "Intake",
                        "purpose": "Collect arrival details at the desk.",
                        // A field with nothing to choose from has no empty list of it.
                        "fields": fields
                    }
                },
                "derivedFromUntrusted": false
            }
        })
    );
}

#[tokio::test]
async fn a_form_nobody_could_fill_in_is_refused() {
    let text = |key: &str| json!({ "key": key, "label": "A", "type": "text", "required": false });
    let choice = |changes: Value| {
        let choice = with(text("a"), json!({ "type": "choice" }));
        json!({ "fields": [with(choice, changes)] })
    };
    let sent = json!({ "title": "Intake", "purpose": "At the desk.", "fields": [text("a")] });
    let wrong = [
        // Nothing to choose from, or no choice.
        choice(json!({ "options": ["Only"] })),
        choice(json!({ "options": [] })),
        choice(json!({})),
        // Two answers that would be kept in one place.
        json!({ "fields": [text("a"), text("b"), text("a")] }),
        json!({ "fields": [text("Not a key")] }),
    ];
    assert_refused(tools::forms_draft_definition(), sent.clone(), &wrong).await;
    let two = with(sent, choice(json!({ "options": ["Yes", "No"] })));
    assert!(draft(&tools::forms_draft_definition(), two).await.is_ok());
}

fn item() -> Value {
    json!({
        "taskId": RECORD,
        "category": "refill",
        "currentPosition": 8,
        "proposedPosition": 3,
        "slaMinutesRemaining": 120
    })
}

#[tokio::test]
async fn an_inbox_item_gets_a_queue_and_a_place_in_it() {
    let tool = tools::inbox_classify();
    assert_eq!(
        draft(&tool, item()).await.unwrap(),
        json!({
            "status": "pending",
            "proposal": {
                "kind": "task.ordering",
                "effect": [
                    { "label": "Queue", "value": "refill" },
                    { "label": "Position", "value": "8 to 3" },
                    { "label": "Minutes left on target", "value": "120" }
                ],
                "affects": [{ "type": "Task", "id": RECORD }],
                "commit": {
                    "method": "PATCH",
                    "path": format!("/bff/v0/tasks/{RECORD}"),
                    "body": {
                        "category": "refill",
                        "queuePosition": 3,
                        "slaMinutesRemaining": 120
                    }
                },
                // Somebody outside the practice wrote it.
                "derivedFromUntrusted": true
            }
        })
    );
}

#[tokio::test]
async fn an_inbox_item_is_never_moved_down() {
    let down = [
        json!({ "proposedPosition": 9 }),
        json!({ "currentPosition": 2 }),
    ];
    assert_refused(tools::inbox_classify(), item(), &down).await;
    let stays = with(item(), json!({ "proposedPosition": 8 }));
    assert!(draft(&tools::inbox_classify(), stays).await.is_ok());
}

#[tokio::test]
async fn an_inbox_has_no_word_for_how_ill_somebody_is() {
    let judging = [
        json!({ "category": "urgent" }),
        json!({ "acuity": "high" }),
        json!({ "urgency": 1 }),
    ];
    assert_refused(tools::inbox_classify(), item(), &judging).await;
}

#[tokio::test]
async fn a_reply_waits_for_a_clinician_and_is_not_sent() {
    for (body, length, from_the_patient) in [
        ("Your results are in the portal.", 31, true),
        // Counted as the people who read it count.
        ("Gr\u{fc}\u{df}e \u{1f642}", 7, false),
    ] {
        let sent = json!({
            "threadId": RECORD,
            "body": body,
            "derivedFromPatientText": from_the_patient
        });
        assert_eq!(
            draft(&tools::messages_draft_reply(), sent).await.unwrap(),
            json!({
                "status": "pending",
                "proposal": {
                    "kind": "message.replyDraft",
                    "effect": [
                        { "label": "Thread", "value": RECORD },
                        { "label": "Characters drafted", "value": length.to_string() },
                        { "label": "Status", "value": "unsent draft" }
                    ],
                    "affects": [],
                    "commit": {
                        "method": "POST",
                        "path": "/bff/v0/tasks",
                        "body": {
                            "kind": "message-reply-draft",
                            "status": "awaiting-review",
                            "threadId": RECORD,
                            "body": body
                        }
                    },
                    "derivedFromUntrusted": from_the_patient
                }
            })
        );
    }
}

fn candidates() -> Value {
    json!({
        "encounterId": RECORD,
        "documentId": OTHER_RECORD,
        "candidates": [
            {
                "concept": { "system": "LOINC", "code": "4548-4", "display": "Haemoglobin A1c" },
                "value": "6.7",
                "unit": "%",
                "effectiveDate": "2026-06-14",
                "source": {
                    "resourceType": "Document", "resourceId": OTHER_RECORD, "field": "page1"
                }
            },
            {
                "concept": { "system": "LOINC", "code": "2093-3" },
                "source": {
                    "resourceType": "Document", "resourceId": OTHER_RECORD, "field": "page2"
                }
            }
        ]
    })
}

#[tokio::test]
async fn what_an_imported_record_seems_to_say_waits_for_a_person() {
    let tool = tools::documents_extract_candidates();
    let body = with(
        candidates(),
        json!({ "kind": "reconciliation", "status": "pending" }),
    );
    assert_eq!(
        draft(&tool, candidates()).await.unwrap(),
        json!({
            "status": "pending",
            "proposal": {
                "kind": "encounter.reconciliation",
                "effect": [
                    { "label": "Source document", "value": OTHER_RECORD },
                    { "label": "Candidates for review", "value": "2" },
                    { "label": "Candidates with a value", "value": "1" }
                ],
                "affects": [{ "type": "Encounter", "id": RECORD }],
                "commit": { "method": "POST", "path": "/bff/v0/encounters", "body": body },
                "derivedFromUntrusted": true
            }
        })
    );
}

#[tokio::test]
async fn a_value_that_cannot_say_where_it_stands_is_refused() {
    let first = candidates()["candidates"][0].clone();
    let wrong = [
        json!({ "candidates": [without(first.clone(), &["source"])] }),
        json!({ "candidates": [with(first, json!({ "effectiveDate": "2025-02-29" }))] }),
        json!({ "candidates": [] }),
    ];
    assert_refused(tools::documents_extract_candidates(), candidates(), &wrong).await;
}

#[tokio::test]
async fn a_draft_can_be_read_back_and_made_as_it_was_shown() {
    let given = draft(&tools::inbox_classify(), item()).await.unwrap();
    let read = openrunic_schema::read(given.clone()).unwrap();
    assert_eq!(serde_json::to_value(&read).unwrap(), given);
    let openrunic_agent_tools::Draft::Pending { proposal } = read else {
        panic!("{given}");
    };
    let request = Request::from(proposal.commit);
    assert_eq!(request.method.to_string(), "PATCH");
    assert_eq!(request.path, format!("/bff/v0/tasks/{RECORD}"));
    assert_eq!(request.query, []);
    assert_eq!(
        request.body.as_ref(),
        Some(&given["proposal"]["commit"]["body"])
    );

    // Nothing else is a draft: not one that only reads, nor one for another address.
    for (field, wrong) in [
        ("method", json!("GET")),
        ("method", json!("DELETE")),
        ("path", json!("/api/v1/tasks")),
        ("body", json!("text")),
    ] {
        let mut other = given.clone();
        other["proposal"]["commit"][field] = wrong;
        let read = openrunic_schema::read::<openrunic_agent_tools::Draft>(other);
        assert!(read.is_err(), "{field}");
    }
}
