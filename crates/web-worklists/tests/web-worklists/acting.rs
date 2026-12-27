//! What somebody does with an item of the inbox, and what the page says about it.

use jiff::SignedDuration;
use openrunic_api_clinical::path::cosign_note;
use openrunic_api_inbox::path::{TASKS, complete_task, messages, task};
use openrunic_app_core::testing::{Role, StandIn, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::clinical::ClinicalNote;
use openrunic_database::tables::inbox::{Message, Task, TaskAssigneeType, TaskStatus};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    Clinic, MYSELF, clinic, id, item, lists, made_up, problem, rows, stand_in, with,
};

const ITEMS: &str = "Inbox items";

/// Tells the API that this item waits, and that it can be asked for by itself.
fn waits(api: &StandIn, item: &Value) {
    lists(api, TASKS, std::slice::from_ref(item));
    let id: Uuid = item["id"].as_str().unwrap().parse().unwrap();
    api.answers("GET", &task(id), item);
}

/// The row that has this in it.
fn row(visitor: &Visitor, about: &str) -> Option<String> {
    let rows = visitor.find(Role::List.named(ITEMS));
    let mut rows = rows.all(Role::ListItem);
    rows.retain(|row| row.text().contains(about));
    rows.first().map(|row| row.text())
}

/// Closes the other item of a stream, so that each of its buttons is there once.
async fn alone(clinic: &Clinic, other: &str) {
    let other: Task = clinic.one("title", other).await;
    let somebody = clinic.demo.signed_in_as("clinician");
    let closed = somebody.post(&complete_task(other.id), &json!({})).await;
    assert_eq!(closed.status, 200, "{}", closed.text());
}

/// Everything that the API was asked to change.
fn changes(api: &StandIn) -> Vec<String> {
    let mut asked = api.asked();
    asked.retain(|asked| asked.method != "GET");
    asked
        .iter()
        .map(|asked| format!("{} {}", asked.method, asked.address))
        .collect()
}

#[tokio::test]
async fn a_refill_is_approved_and_the_page_says_what_that_is_and_is_not() {
    let clinic = clinic().await;
    let title = "Levothyroxine 75 mcg, portal request";
    let refill: Task = clinic.one("title", title).await;
    let mut visitor = clinic.doctor("/inbox?stream=refills&assignment=mine").await;
    visitor.press("Approve refill").await;

    // The list is the one that was picked before.
    assert_eq!(visitor.address(), "/inbox?stream=refills&assignment=mine");
    let said = visitor.find(Role::Status);
    said.says("Refill approved");
    said.says("No prescription was changed or sent to a pharmacy.");
    visitor.sees("No refills waiting");
    let done = clinic.task_now(refill.id).await;
    assert_eq!(done.status, TaskStatus::Done);
    assert_eq!(done.outcome.as_deref(), Some("Refill approved"));
    // It is over: nothing here opens it again.
    visitor.finds_no("Undo");
    visitor.reload().await;
    visitor.does_not_see("Refill approved");
}

#[tokio::test]
async fn a_task_is_closed_in_its_row() {
    let (api, mut visitor) = stand_in().await;
    let renewal = item(20, "GENERAL", json!({ "title": "Renew the authorisation" }));
    waits(&api, &renewal);
    api.answers("POST", &complete_task(id(20)), &renewal);
    visitor.open("/inbox").await;
    lists(&api, TASKS, &[]);
    visitor.press("Mark done").await;

    let said = visitor.find(Role::Status);
    said.says("Task closed");
    said.says("Renew the authorisation");
    visitor.sees("Inbox zero, for now");
    // There is nothing to say about how it ended, and nothing is made up.
    assert_eq!(api.took("POST", &complete_task(id(20))).json(), json!({}));
}

#[tokio::test]
async fn an_item_is_taken_from_the_team_and_can_be_given_back() {
    let clinic = clinic().await;
    let title = "Atorvastatin 20 mg, three refills requested";
    let refill: Task = clinic.one("title", title).await;
    let me = clinic.demo.principal("clinician").subject;
    for list in [
        "/inbox?stream=refills",
        "/inbox?stream=refills&assignment=team",
    ] {
        let mut visitor = clinic.doctor(list).await;
        let of_the_team = row(&visitor, title).unwrap();
        assert!(
            of_the_team.ends_with("Team pool Approve refill Assign to me"),
            "{of_the_team}"
        );
        visitor.press("Assign to me").await;

        // It stays where it was, also in the list of the team, so that it can be given back.
        visitor.find(Role::Status).says("Assigned to you");
        let mine = row(&visitor, title).unwrap();
        assert!(mine.ends_with("Mine Approve refill Undo"), "{mine}");
        let taken = clinic.task_now(refill.id).await;
        assert_eq!(taken.assignee_type, TaskAssigneeType::User);
        assert_eq!(
            taken.assignee_user_id.map(|id| id.to_string()).as_ref(),
            Some(&me)
        );
        assert_eq!(taken.assignee_team_key, None);

        visitor.press("Undo").await;
        visitor.find(Role::Status).says("Given back to the team");
        assert_eq!(row(&visitor, title), Some(of_the_team));
        visitor.finds_no("Undo");
        let back = clinic.task_now(refill.id).await;
        assert_eq!(back.assignee_type, TaskAssigneeType::Team);
        assert_eq!(back.assignee_team_key, refill.assignee_team_key);
    }
    // What is only held in place is no item of the team, and is not counted as one.
    let held = format!("/inbox?assignment=team&taken={}", refill.id);
    let before = clinic.doctor(&held).await;
    before.find("Everything 6");
    let mut visitor = clinic.doctor("/inbox?stream=refills&assignment=team").await;
    visitor.press("Assign to me").await;
    visitor.find("Everything 5");
    assert_eq!(rows(&visitor, ITEMS).len(), 1);
    // Whoever goes on sees the list of the team as it is.
    visitor.press("Refills 0").await;
    visitor.sees("No refills waiting");
}

/// A form with another address is another form to the browser. What had the focus in it would be gone with it, and
/// whoever works without a mouse would be back at the beginning.
#[tokio::test]
async fn the_list_stays_the_same_form_after_an_item_was_taken() {
    let (api, mut visitor) = stand_in().await;
    let pool =
        json!({ "assigneeType": "TEAM", "assigneeUserId": null, "assigneeTeamKey": "nursing" });
    let of_the_team = item(20, "REFILL", pool);
    waits(&api, &of_the_team);
    let mine = json!({ "assigneeType": "USER", "assigneeUserId": MYSELF, "assigneeTeamKey": null });
    api.answers("PATCH", &task(id(20)), &with(of_the_team, mine));
    let refusal = problem(409, "Conflict", "That task is already finished.");
    api.says("POST", &complete_task(id(20)), 409, &refusal);
    visitor.open("/inbox?stream=refills").await;
    visitor.press("Assign to me").await;
    assert!(
        visitor.address().contains("taken="),
        "{}",
        visitor.address()
    );
    visitor.press("Approve refill").await;

    assert_eq!(visitor.status(), 422);
    assert_eq!(visitor.address(), "/inbox?stream=refills");
}

/// Tries all that can be done with the item 20 from a page that is old by now, also when its button is gone.
async fn tries_everything(visitor: &mut Visitor) {
    for way in ["finish", "take", "release", "reply"] {
        let fields = [(way, id(20).to_string()), ("body", "Thanks.".to_owned())];
        let answer = made_up(visitor, "/inbox?team=nursing", &fields).await;
        assert_eq!(answer, 422, "{way}");
    }
}

#[tokio::test]
async fn an_item_that_a_colleague_has_taken_stays_theirs() {
    let (api, mut visitor) = stand_in().await;
    let pool =
        json!({ "assigneeType": "TEAM", "assigneeUserId": null, "assigneeTeamKey": "nursing" });
    let of_the_team = item(20, "REFILL", pool);
    waits(&api, &of_the_team);
    visitor.open("/inbox").await;
    let theirs =
        json!({ "assigneeType": "USER", "assigneeUserId": id(60), "assigneeTeamKey": null });
    api.answers("GET", &task(id(20)), &with(of_the_team, theirs));
    for button in ["Approve refill", "Assign to me"] {
        visitor.press(button).await;
        assert_eq!(visitor.status(), 422);
        visitor.sees("Somebody else has taken this item in the meantime.");
    }
    tries_everything(&mut visitor).await;
    assert!(changes(&api).is_empty());
}

#[tokio::test]
async fn an_item_that_is_over_stays_as_it_ended() {
    let (api, mut visitor) = stand_in().await;
    let pool =
        json!({ "assigneeType": "TEAM", "assigneeUserId": null, "assigneeTeamKey": "nursing" });
    let of_the_team = item(20, "REFILL", pool);
    waits(&api, &of_the_team);
    visitor.open("/inbox").await;
    for status in ["DONE", "CANCELLED", "EXPIRED"] {
        let over = with(of_the_team.clone(), json!({ "status": status }));
        api.answers("GET", &task(id(20)), &over);
        for button in ["Approve refill", "Assign to me"] {
            visitor.press(button).await;
            assert_eq!(visitor.status(), 422);
            visitor.sees("Somebody has closed this item in the meantime.");
        }
        tries_everything(&mut visitor).await;
    }
    assert!(changes(&api).is_empty());
    // Whatever is only put aside or begun is not over.
    for status in ["IN_PROGRESS", "ON_HOLD"] {
        let waiting = with(of_the_team.clone(), json!({ "status": status }));
        api.answers("GET", &task(id(20)), &waiting);
        api.answers("POST", &complete_task(id(20)), &waiting);
        visitor.press("Approve refill").await;
        visitor.find(Role::Status).says("Refill approved");
    }
}

/// The address says which item was taken a moment ago. It can be old by the time somebody opens it, or be made up.
#[tokio::test]
async fn only_what_is_open_and_ones_own_is_held_in_the_list() {
    let (api, mut visitor) = stand_in().await;
    lists(&api, TASKS, &[]);
    let taken = item(20, "REFILL", json!({}));
    for (different, is_held) in [
        (json!({}), true),
        (json!({ "status": "DONE" }), false),
        (json!({ "assigneeUserId": id(60) }), false),
        (
            json!({ "assigneeType": "TEAM", "assigneeUserId": null, "assigneeTeamKey": "nursing" }),
            false,
        ),
    ] {
        api.answers("GET", &task(id(20)), &with(taken.clone(), different));
        let held = format!("/inbox?assignment=team&taken={}&team=nursing", id(20));
        visitor.open(&held).await;
        if is_held {
            visitor.find("Undo");
        } else {
            visitor.sees("Inbox zero, for now");
            visitor.finds_no("Undo");
        }
    }
}

#[tokio::test]
async fn a_message_is_answered_and_its_item_closed() {
    let clinic = clinic().await;
    let title = "Asks whether to finish the antibiotic course";
    let question: Task = clinic.one("title", title).await;
    let mut visitor = clinic.doctor("/inbox?assignment=mine").await;
    visitor.press("Reply").await;

    let address = format!("/inbox?assignment=mine&reply={}", question.id);
    assert_eq!(visitor.address(), address);
    let dialog = visitor.find(Role::Dialog.named("Reply to Syntheta Fakeley"));
    dialog.says("Your reply will be sent to the patient via the portal.");
    assert_eq!(visitor.focus().unwrap().name(), "Message");

    // There has to be something in it.
    visitor.fill("Message", "   ");
    visitor.press("Send reply").await;
    assert_eq!(visitor.status(), 422);
    assert_eq!(
        visitor.find("Message").mistake().as_deref(),
        Some("Write the message first.")
    );

    visitor.fill("Message", " Finish the course, please. ");
    visitor.press("Send reply").await;
    assert_eq!(visitor.address(), "/inbox?assignment=mine");
    let said = visitor.find(Role::Status);
    said.says("Reply sent");
    assert_eq!(row(&visitor, title), None);
    visitor.finds_no(Role::Dialog);
    assert_eq!(clinic.task_now(question.id).await.status, TaskStatus::Done);
    let thread = Filter::default().is("threadId", question.subject_id.unwrap());
    let sent = clinic.demo.rows::<Message>(&thread).await.unwrap();
    assert!(
        sent.iter()
            .any(|message| message.body == "Finish the course, please.")
    );
}

#[tokio::test]
async fn an_answer_can_be_left_and_is_not_kept() {
    let clinic = clinic().await;
    let mut visitor = clinic.doctor("/inbox?assignment=mine").await;
    for way in ["Cancel", "Close"] {
        visitor.press("Reply").await;
        visitor.fill("Message", "Not this.");
        visitor.press(way).await;
        visitor.finds_no(Role::Dialog);
        visitor.press("Reply").await;
        assert_eq!(visitor.find("Message").value(), "");
        visitor.press("Cancel").await;
    }
    assert!(changes(&clinic.api).is_empty());
}

#[tokio::test]
async fn a_message_that_a_colleague_has_answered_is_not_answered_again() {
    let (api, mut visitor) = stand_in().await;
    let about = json!({ "subjectType": "MessageThread", "subjectId": id(70) });
    let question = item(20, "MESSAGE", about);
    waits(&api, &question);
    visitor.open(&format!("/inbox?reply={}", id(20))).await;
    visitor.fill("Message", "Finish the course, please.");
    lists(&api, TASKS, &[]);
    api.answers(
        "GET",
        &task(id(20)),
        &with(question, json!({ "status": "DONE" })),
    );
    visitor.press("Send reply").await;

    assert_eq!(visitor.status(), 422);
    let field = visitor.find("Message");
    assert_eq!(field.value(), "Finish the course, please.");
    assert!(
        field
            .mistake()
            .unwrap()
            .contains("your message was not sent")
    );
    assert!(changes(&api).is_empty());
}

#[tokio::test]
async fn an_answer_that_does_not_arrive_is_still_there() {
    let (api, mut visitor) = stand_in().await;
    let about = json!({ "subjectType": "MessageThread", "subjectId": id(70) });
    waits(&api, &item(20, "MESSAGE", about));
    api.is_silent("POST", &messages(id(70)));
    visitor.open(&format!("/inbox?reply={}", id(20))).await;
    visitor.fill("Message", "Finish the course, please.");
    visitor.press("Send reply").await;

    let dialog = visitor.find(Role::Dialog);
    dialog.says("It is not certain whether this was saved.");
    assert_eq!(
        visitor.find("Message").value(),
        "Finish the course, please."
    );
    visitor.does_not_see("Reply sent");
    // Nothing is closed for a message that may not be there.
    assert_eq!(changes(&api), [format!("POST {}", messages(id(70)))]);
}

#[tokio::test]
async fn an_answer_outlives_the_session_of_whoever_wrote_it() {
    let clinic = clinic().await;
    let mut visitor = clinic.doctor("/inbox?assignment=mine").await;
    visitor.press("Reply").await;
    visitor.fill("Message", "Finish the course, please.");
    clinic.server.passes(SignedDuration::from_mins(16));
    visitor.press("Send reply").await;

    visitor.sees("Your session has ended.");
    visitor.does_not_see("Finish the course, please.");
    visitor.find("Send it again");
    assert!(changes(&clinic.api).is_empty());
}

#[tokio::test]
async fn an_answer_that_was_sent_is_not_sent_again_when_only_the_item_stays_open() {
    let (api, mut visitor) = stand_in().await;
    let about = json!({ "subjectType": "MessageThread", "subjectId": id(70) });
    let question = item(20, "MESSAGE", about);
    waits(&api, &question);
    let sent = json!({
        "id": id(71), "threadId": id(70), "senderType": "USER", "body": "Finish the course, please.",
        "sentAt": "2026-08-12T10:20:00.000Z", "createdAt": "2026-08-12T10:20:00.000Z",
        "updatedAt": "2026-08-12T10:20:00.000Z",
    });
    api.answers("POST", &messages(id(70)), &sent);
    api.is_silent("POST", &complete_task(id(20)));
    visitor.open(&format!("/inbox?reply={}", id(20))).await;
    visitor.fill("Message", "Finish the course, please.");
    visitor.press("Send reply").await;

    let said = visitor.find(Role::Alert);
    said.says("Reply sent, item still open");
    said.says("do not send it again");
    visitor.finds_no(Role::Dialog);
    visitor.finds_no("Reply");
    api.answers("POST", &complete_task(id(20)), &question);
    visitor.press("Mark done").await;
    visitor.find(Role::Status).says("Task closed");
    let expected = [
        messages(id(70)),
        complete_task(id(20)),
        complete_task(id(20)),
    ];
    assert_eq!(changes(&api), expected.map(|path| format!("POST {path}")));
}

#[tokio::test]
async fn a_note_is_cosigned_before_its_item_is_closed() {
    let clinic = clinic().await;
    let title = "Well-child visit note, 8 Aug, Dr. Lindqvist";
    let asked: Task = clinic.one("title", title).await;
    alone(&clinic, "Acute visit note, 9 Aug, awaiting cosign").await;
    let mut visitor = clinic.doctor("/inbox?stream=cosign").await;
    visitor.press("Cosign note").await;

    let said = visitor.find(Role::Status);
    said.says("Note cosigned");
    said.says(title);
    visitor.sees("No cosign waiting");
    assert_eq!(clinic.task_now(asked.id).await.status, TaskStatus::Done);
    let note: ClinicalNote = clinic
        .one("id", &asked.subject_id.unwrap().to_string())
        .await;
    assert!(note.cosigned_at.is_some());
}

#[tokio::test]
async fn a_note_that_cannot_be_cosigned_leaves_its_item_open() {
    let (api, mut visitor) = stand_in().await;
    let about = json!({ "subjectType": "ClinicalNote", "subjectId": id(80) });
    waits(&api, &item(20, "COSIGN", about));
    let why = problem(
        409,
        "Conflict",
        "A clinical note must be signed before it can be cosigned.",
    );
    api.says("POST", &cosign_note(id(80)), 409, &why);
    visitor.open("/inbox").await;
    visitor.press("Cosign note").await;

    assert_eq!(visitor.status(), 422);
    visitor.sees("A clinical note must be signed before it can be cosigned.");
    visitor.does_not_see("Note cosigned");
    assert_eq!(rows(&visitor, ITEMS).len(), 1);
    assert_eq!(changes(&api), [format!("POST {}", cosign_note(id(80)))]);
}

#[tokio::test]
async fn what_the_api_refuses_stays_in_the_list_with_the_reason() {
    let (api, mut visitor) = stand_in().await;
    waits(&api, &item(20, "REFILL", json!({})));
    let refusal = problem(409, "Conflict", "That task is already finished.");
    api.says("POST", &complete_task(id(20)), 409, &refusal);
    visitor.open("/inbox?stream=refills").await;
    visitor.press("Approve refill").await;

    assert_eq!(visitor.status(), 422);
    visitor.sees("That task is already finished.");
    visitor.does_not_see("Refill approved");
    assert_eq!(rows(&visitor, ITEMS).len(), 1);
    assert_eq!(visitor.address(), "/inbox?stream=refills");

    api.is_silent("POST", &complete_task(id(20)));
    visitor.press("Approve refill").await;
    visitor.sees("It is not certain whether this was saved.");
    visitor.does_not_see("Refill approved");
}

#[tokio::test]
async fn a_result_is_read_before_it_is_signed() {
    let clinic = clinic().await;
    let title = "Thyroid panel back, TSH above range";
    let asked: Task = clinic.one("title", title).await;
    alone(&clinic, "Urinalysis back, all in range").await;
    let mut visitor = clinic.doctor("/inbox?stream=results&assignment=team").await;
    visitor.press("Review result").await;

    // It leads to the values, in the queue that the report waits in.
    let report = asked.subject_id.unwrap();
    assert_eq!(
        visitor.address(),
        format!("/results?assignment=team&report={report}")
    );
    visitor.find(Role::Table.named("Thyroid panel, values against their reference ranges"));
    assert!(changes(&clinic.api).is_empty());

    // And a form that is not on the page does not close it unread.
    let fields = [("finish", asked.id.to_string())];
    assert_eq!(made_up(&mut visitor, "/inbox", &fields).await, 422);
    assert_eq!(clinic.task_now(asked.id).await.status, TaskStatus::Open);
    assert!(clinic.report("Thyroid panel").await.reviewed_at.is_none());
}

#[tokio::test]
async fn whose_an_item_is_was_said_by_whoever_is_signed_in() {
    let (api, mut visitor) = stand_in().await;
    let pool =
        json!({ "assigneeType": "TEAM", "assigneeUserId": null, "assigneeTeamKey": "nursing" });
    let of_the_team = item(20, "REFILL", pool);
    waits(&api, &of_the_team);
    api.answers("PATCH", &task(id(20)), &item(20, "REFILL", json!({})));
    visitor.open("/inbox").await;
    visitor.press("Assign to me").await;
    let sent = api.took("PATCH", &task(id(20)));
    let mine = json!({ "assigneeType": "USER", "assigneeUserId": MYSELF });
    assert_eq!(sent.json(), mine);
    // A colleague can take it at the same moment. The API refuses whoever comes second.
    let seen = "?unchangedSince=2026-08-11T09%3A00%3A00.000Z";
    assert!(sent.address.ends_with(seen), "{}", sent.address);
}
