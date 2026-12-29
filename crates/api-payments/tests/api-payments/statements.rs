//! Statements: what a patient is told they owe, when they are reminded, and when that stops.

use openrunic_api_core::Page;
use openrunic_api_payments::{path, statements::StatementAnswer};
use openrunic_database::{
    Filter,
    tables::financial::{Statement, StatementDelivery, StatementStatus},
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{
    Step, alter, bill, days_ago, entries, in_the_portal, just_now, link, noted, patient, practice,
    refusal, row, sent, statement, stranger,
};

#[tokio::test]
async fn a_statement_starts_as_a_draft_that_nobody_was_reminded_of() {
    let demo = practice().await;
    let patient = stranger(&demo).await;
    let biller = demo.signed_in_as("biller");
    let answer = biller
        .post(path::STATEMENTS, &bill(patient, &json!({})))
        .await;
    assert_eq!(
        answer.status, 201,
        "nobody has to look after the patient: {answer}"
    );
    let statement: StatementAnswer = answer.json().unwrap();
    assert_eq!(answer.header("location"), path::statement(statement.id));
    let expected = StatementAnswer {
        id: statement.id,
        patient_id: patient,
        status: StatementStatus::Draft,
        balance_cents: 2_500,
        currency: "USD".to_owned(),
        dunning_cycle: 0,
        last_notice_at: None,
        hold_until: None,
        hold_reason: None,
        closed_reason: None,
        period_start: None,
        period_end: None,
        generated_at: statement.generated_at,
        delivered_via: None,
        delivered_at: None,
        pdf_storage_key: None,
        pay_link_set: false,
        pay_link_expires_at: None,
        paid_at: None,
        created_at: statement.created_at,
        updated_at: statement.updated_at,
    };
    assert_eq!(statement, expected);
    assert!(just_now(statement.generated_at));
}

#[tokio::test]
async fn a_statement_keeps_everything_that_is_said_about_it() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let said = json!({
        "patientId": patient,
        "status": "SENT",
        "balanceCents": -100,
        "currency": "EUR",
        "dunningCycle": 12,
        "lastNoticeAt": "2026-08-10T00:00:00.000Z",
        "holdUntil": "2026-10-01T00:00:00.000Z",
        "holdReason": "Awaiting the insurer.",
        "closedReason": "Settled by hand.",
        "periodStart": "2026-07-01",
        "periodEnd": "2026-07-01",
        "generatedAt": "2026-08-01T00:00:00.000Z",
        "deliveredVia": "PRINT",
        "pdfStorageKey": "statements/test.pdf",
        "payLinkExpiresAt": "2026-09-01T00:00:00.000Z",
    });
    let mut new = said.clone();
    new["payLinkToken"] = json!(link());
    let made = biller.post(path::STATEMENTS, &new).await;
    assert_eq!(made.status, 201, "{made}");
    let made: StatementAnswer = made.json().unwrap();
    let read = biller.get(&path::statement(made.id)).await;
    assert_eq!(read.json::<StatementAnswer>().unwrap(), made);
    assert!(made.pay_link_set);
    let made = json!(made);
    for (name, value) in said.as_object().unwrap() {
        assert_eq!(&made[name], value, "{name}");
    }
}

#[tokio::test]
async fn a_wrong_statement_is_refused_with_everything_that_is_wrong_with_it() {
    let demo = practice().await;
    let patient = stranger(&demo).await;
    let backwards = ("periodEnd", "periodEnd must not precede periodStart");
    let for_ever = ("payLinkExpiresAt", "a pay link must expire");
    let no_reason = ("holdReason", "a hold must say why");
    let link = "l".repeat(32);
    let wrong = [
        (
            json!({ "periodStart": "2026-07-31", "periodEnd": "2026-07-30" }),
            vec![backwards],
        ),
        (json!({ "payLinkToken": link }), vec![for_ever]),
        (
            json!({ "holdUntil": "2026-10-01T00:00:00Z" }),
            vec![no_reason],
        ),
        (
            json!({
                "periodStart": "2026-07-31",
                "periodEnd": "2026-07-30",
                "payLinkToken": link,
                "holdUntil": "2026-10-01T00:00:00Z",
            }),
            vec![backwards, for_ever, no_reason],
        ),
    ];
    let biller = demo.signed_in_as("biller");
    for (except, expected) in wrong {
        let answer = biller.post(path::STATEMENTS, &bill(patient, &except)).await;
        let (status, detail, issues) = refusal(&answer);
        assert_eq!(
            (status, detail.as_str()),
            (422, "The request body failed validation.")
        );
        let issues: Vec<_> = issues
            .iter()
            .map(|(at, why)| (at.as_str(), why.as_str()))
            .collect();
        assert_eq!(issues, expected);
    }
    for (field, value) in [
        ("dunningCycle", json!(13)),
        ("currency", json!("EURO")),
        ("payLinkToken", json!("short")),
        ("balanceCents", json!(12.5)),
        ("balanceCents", json!(2_147_483_648_i64)),
        ("periodStart", json!("2026-02-30")),
    ] {
        let answer = biller
            .post(path::STATEMENTS, &bill(patient, &json!({ field: value })))
            .await;
        let (status, _, issues) = refusal(&answer);
        assert_eq!((status, issues[0].0.as_str()), (422, field), "{answer}");
    }
    let nobody = Uuid::now_v7();
    let answer = biller
        .post(path::STATEMENTS, &bill(nobody, &json!({})))
        .await;
    assert_eq!(
        refusal(&answer),
        (404, "No such patient.".to_owned(), vec![])
    );
}

/// Whoever has the link can open the bill, so it goes to the patient and to nobody else: into no answer,
/// not into the trail and not into the log.
#[tokio::test]
async fn nobody_is_told_what_opens_the_page_where_a_bill_is_paid() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let (first, second) = (link(), link());
    let until = "2100-01-01T00:00:00.000Z";
    let opened_by = |token: &str| json!({ "payLinkToken": token, "payLinkExpiresAt": until });

    let made = biller
        .post(path::STATEMENTS, &bill(patient, &opened_by(&first)))
        .await;
    let id = made.json::<StatementAnswer>().unwrap().id;
    let generated = biller.post(&path::generate_statement(id), &json!({})).await;
    let mut by_mail = opened_by(&second);
    by_mail["deliveredVia"] = json!("EMAIL");
    let sent = biller.post(&path::send_statement(id), &by_mail).await;
    let reminded = biller
        .post(&path::send_notice(id), &json!({ "deliveredVia": "PORTAL" }))
        .await;
    let corrected = biller
        .patch(&path::statement(id), &json!({ "balanceCents": 1 }))
        .await;
    let read = biller.get(&path::statement(id)).await;
    let mut answers = vec![made, generated, sent, reminded, corrected, read];
    for answer in &answers {
        let statement: StatementAnswer = answer.json().unwrap();
        assert!(statement.pay_link_set, "{answer}");
        assert_eq!(statement.pay_link_expires_at.unwrap().to_string(), until);
    }
    assert_eq!(
        row::<Statement>(&demo, id).await.pay_link_token.as_deref(),
        Some(&*second)
    );

    let list = biller
        .get(&format!("{}?patientId={patient}", path::STATEMENTS))
        .await;
    assert!(list.json::<Page<StatementAnswer>>().unwrap().data[0].pay_link_set);
    let the_same_again = biller
        .post(path::STATEMENTS, &bill(patient, &opened_by(&second)))
        .await;
    assert_eq!(the_same_again.status, 409, "{the_same_again}");
    let mut too_long = opened_by(&second.repeat(5));
    too_long["deliveredVia"] = json!("EMAIL");
    let too_long = biller.post(&path::send_statement(id), &too_long).await;
    assert_eq!(too_long.status, 422, "{too_long}");
    answers.extend([list, the_same_again, too_long]);

    let mut everywhere: Vec<_> = answers.iter().map(ToString::to_string).collect();
    everywhere.push(json!(demo.trail().await.unwrap()).to_string());
    everywhere.extend(demo.log());
    for said in everywhere {
        assert!(!said.contains(&first) && !said.contains(&second), "{said}");
    }
}

#[tokio::test]
async fn statements_are_found_by_what_became_of_them_and_when_they_were_generated() {
    let demo = practice().await;
    let (patient, other) = (patient(&demo).await, patient(&demo).await);
    let first = json!({
        "generatedAt": "2001-01-05T09:00:00Z",
        "createdAt": "2001-01-20T09:00:00Z",
        "balanceCents": 300,
    });
    let first = statement(&demo, patient, first).await.id;
    let second = json!({
        "generatedAt": "2001-01-12T09:00:00Z",
        "createdAt": "2001-01-13T09:00:00Z",
        "balanceCents": 200,
        "status": "SENT",
        "dunningCycle": 2,
    });
    let second = statement(&demo, other, second).await.id;

    let biller = demo.signed_in_as("biller");
    let found = async |query: &str| -> Vec<Uuid> {
        let answer = biller.get(&format!("{}?{query}", path::STATEMENTS)).await;
        assert_eq!(answer.status, 200, "{query}: {answer}");
        let page: Page<StatementAnswer> = answer.json().unwrap();
        page.data.iter().map(|statement| statement.id).collect()
    };
    let that_month = "from=2001-01-01T00:00:00Z&to=2001-02-01T00:00:00Z";
    let ways = [
        (String::new(), vec![first, second]),
        (format!("patientId={other}"), vec![second]),
        ("status=SENT".to_owned(), vec![second]),
        ("status=DRAFT".to_owned(), vec![first]),
        ("dunningCycle=2".to_owned(), vec![second]),
        ("dunningCycle=3".to_owned(), vec![]),
        ("order=desc".to_owned(), vec![second, first]),
        ("sort=balanceCents".to_owned(), vec![second, first]),
        ("sort=createdAt".to_owned(), vec![second, first]),
        ("sort=createdAt&order=desc".to_owned(), vec![first, second]),
        ("pageSize=1&page=2".to_owned(), vec![second]),
    ];
    for (query, expected) in ways {
        assert_eq!(
            found(&format!("{that_month}&{query}")).await,
            expected,
            "{query}"
        );
    }
    let since = "from=2001-01-12T09:00:00Z&to=2001-02-01T00:00:00Z";
    assert_eq!(
        found(since).await,
        [second],
        "the first moment belongs to it"
    );
    let until = "from=2001-01-01T00:00:00Z&to=2001-01-12T09:00:00Z";
    assert_eq!(found(until).await, [first], "and the last one does not");

    // One that was settled through its account keeps its state, and so does one on which the practice owes something. One
    // that has come to an end keeps its amount.
    for (balance, status, state) in [
        (1, "DRAFT", "true"),
        (1, "SENT", "true"),
        (0, "SENT", "false"),
        (-5, "SENT", "false"),
        (1, "PAID", "false"),
        (1, "VOID", "false"),
        (1, "WRITTEN_OFF", "false"),
    ] {
        let change = json!({ "balanceCents": balance, "status": status });
        alter::<Statement>(&demo, &Filter::default().is("id", first), change).await;
        for asked in ["true", "false"] {
            let mut expected = vec![first];
            expected.retain(|_| asked == state);
            if asked == "true" {
                expected.push(second);
            }
            let query = format!("{that_month}&isOwed={asked}");
            assert_eq!(found(&query).await, expected, "{balance} {status} {asked}");
        }
    }
}

/// A hold until the end of the year 9999 means for ever, and is later than the last moment there is.
#[tokio::test]
async fn a_balance_that_is_on_hold_for_ever_is_listed_with_the_others() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let for_ever = json!({ "holdUntil": "9999-12-31T23:59:59.999", "holdReason": "Disputed." });
    let held = sent(&demo, patient, 60, for_ever).await;
    let other = sent(&demo, patient, 30, json!({})).await;

    let list = format!("{}?patientId={patient}", path::STATEMENTS);
    let answer = biller.get(&list).await;
    assert_eq!(answer.status, 200, "{answer}");
    let page: Page<StatementAnswer> = answer.json().unwrap();
    let expected = [held.clone(), other].map(StatementAnswer::from);
    assert_eq!(page.data, expected);
    let last = "9999-12-30T22:00:00.999Z";
    assert_eq!(json!(page)["data"][0]["holdUntil"], last);

    let by_mail = json!({ "deliveredVia": "EMAIL" });
    let answer = biller.post(&path::send_notice(held.id), &by_mail).await;
    let sentence = format!("This balance is on hold until {last}.");
    assert_eq!(refusal(&answer), (409, sentence, vec![]));
}

#[tokio::test]
async fn a_correction_changes_what_it_names_and_nothing_else() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let before = StatementAnswer::from(sent(&demo, patient, 5, json!({})).await);
    let biller = demo.signed_in_as("biller");
    let change = async |change: Value| -> StatementAnswer {
        let answer = biller.patch(&path::statement(before.id), &change).await;
        assert_eq!(answer.status, 200, "{answer}");
        answer.json().unwrap()
    };

    let after = change(json!({ "dunningCycle": 3 })).await;
    let expected = StatementAnswer {
        dunning_cycle: 3,
        updated_at: after.updated_at,
        ..before.clone()
    };
    assert_eq!(after, expected);

    let everything = json!({
        "balanceCents": -1,
        "dunningCycle": 1,
        "periodStart": "2026-07-01",
        "periodEnd": "2026-07-31",
        "pdfStorageKey": "statements/test.pdf",
    });
    let after = json!(change(everything.clone()).await);
    for (name, value) in everything.as_object().unwrap() {
        assert_eq!(&after[name], value, "{name}");
    }
}

/// Each of these has a route of its own, which says when, by whom and why, or it follows from one.
#[tokio::test]
async fn what_became_of_a_statement_cannot_be_corrected() {
    let demo = practice().await;
    let before = sent(&demo, patient(&demo).await, 5, json!({})).await;
    let biller = demo.signed_in_as("biller");
    for change in [
        json!({ "status": "PAID" }),
        json!({ "paidAt": "2026-08-11T09:00:00Z" }),
        json!({ "holdUntil": "2100-01-01T00:00:00Z", "holdReason": "Disputed." }),
        json!({ "closedReason": "Uncollectable." }),
        json!({ "deliveredAt": "2026-08-11T09:00:00Z" }),
        json!({ "dunningCycle": 0 }),
        json!({}),
    ] {
        let answer = biller.patch(&path::statement(before.id), &change).await;
        assert_eq!(answer.status, 422, "{change}: {answer}");
    }
    assert_eq!(row::<Statement>(&demo, before.id).await, before);
}

/// A statement from before this was checked can be the wrong way round. Whoever corrects something else
/// about it is not to blame for that.
#[tokio::test]
async fn a_period_cannot_end_before_it_starts_whichever_end_is_moved() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let july = json!({ "periodStart": "2026-07-01", "periodEnd": "2026-07-31" });
    let july = statement(&demo, patient, july).await.id;
    let ways = [
        (json!({ "periodEnd": "2026-06-30" }), 422),
        (json!({ "periodStart": "2026-08-01" }), 422),
        (
            json!({ "periodStart": "2026-08-31", "periodEnd": "2026-08-01" }),
            422,
        ),
        (json!({ "periodEnd": "2026-07-01" }), 200),
        (
            json!({ "periodStart": "2026-08-01", "periodEnd": "2026-08-31" }),
            200,
        ),
    ];
    for (change, expected) in ways {
        let answer = biller.patch(&path::statement(july), &change).await;
        assert_eq!(answer.status, expected, "{change}: {answer}");
        if expected == 422 {
            let said = "periodEnd must not precede periodStart".to_owned();
            assert_eq!(refusal(&answer).2, [("periodEnd".to_owned(), said)]);
        }
    }

    let backwards = json!({ "periodStart": "2026-07-31", "periodEnd": "2026-07-01" });
    let backwards = path::statement(statement(&demo, patient, backwards).await.id);
    assert_eq!(
        biller
            .patch(&backwards, &json!({ "balanceCents": 1 }))
            .await
            .status,
        200
    );
    let still = json!({ "periodEnd": "2026-07-30" });
    assert_eq!(biller.patch(&backwards, &still).await.status, 422);

    // A period of which only one end is known is in order.
    for one_end in ["periodStart", "periodEnd"] {
        let open = statement(&demo, patient, json!({ one_end: "2026-07-01" })).await;
        let later = json!({ one_end: "2026-08-01" });
        let answer = biller.patch(&path::statement(open.id), &later).await;
        assert_eq!(answer.status, 200, "{later}: {answer}");
    }

    // What makes no sense by itself is refused before anybody looks for the statement.
    let nowhere = path::statement(Uuid::now_v7());
    let both = json!({ "periodStart": "2026-08-31", "periodEnd": "2026-08-01" });
    assert_eq!(biller.patch(&nowhere, &both).await.status, 422);
    let one = json!({ "periodEnd": "2026-08-01" });
    assert_eq!(biller.patch(&nowhere, &one).await.status, 404);
}

#[tokio::test]
async fn generating_a_draft_says_when_and_what_is_owed_by_then() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let old = json!({ "generatedAt": days_ago(40), "pdfStorageKey": "statements/old.pdf" });
    let said = json!({ "balanceCents": 9_900, "pdfStorageKey": "statements/test.pdf" });
    let ways = [
        (json!({}), 2_500, "statements/old.pdf"),
        (said, 9_900, "statements/test.pdf"),
    ];
    for (body, balance, document) in ways {
        let draft = statement(&demo, patient, old.clone()).await;
        let answer = biller
            .post(&path::generate_statement(draft.id), &body)
            .await;
        assert_eq!(answer.status, 200, "{answer}");
        let generated: StatementAnswer = answer.json().unwrap();
        assert_eq!(generated.status, StatementStatus::Generated);
        assert_eq!(
            (generated.balance_cents, generated.dunning_cycle),
            (balance, 0)
        );
        assert_eq!(generated.pdf_storage_key.as_deref(), Some(document));
        assert!(just_now(generated.generated_at));
        assert_eq!(generated.delivered_at, None);
    }
}

#[tokio::test]
async fn sending_a_statement_says_how_and_when() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let waiting = statement(&demo, patient, json!({ "status": "GENERATED" })).await;
    let address = path::send_statement(waiting.id);

    let (status, _, issues) = refusal(&biller.post(&address, &json!({})).await);
    assert_eq!((status, issues[0].0.as_str()), (422, "deliveredVia"));
    let for_ever = json!({ "deliveredVia": "EMAIL", "payLinkToken": "l".repeat(32) });
    let said = "a pay link must expire".to_owned();
    let answer = biller.post(&address, &for_ever).await;
    assert_eq!(refusal(&answer).2, [("payLinkExpiresAt".to_owned(), said)]);
    assert_eq!(row::<Statement>(&demo, waiting.id).await, waiting);

    let answer = biller
        .post(&address, &json!({ "deliveredVia": "SMS" }))
        .await;
    assert_eq!(answer.status, 200, "{answer}");
    let sent: StatementAnswer = answer.json().unwrap();
    assert_eq!(sent.status, StatementStatus::Sent);
    assert_eq!(sent.delivered_via, Some(StatementDelivery::Sms));
    assert!(just_now(sent.delivered_at.unwrap()));
    assert_eq!((sent.pay_link_set, sent.dunning_cycle), (false, 0));
    assert_eq!(sent.generated_at, waiting.generated_at);
}

#[tokio::test]
async fn a_statement_goes_only_where_it_can_go() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let steps: [(Step, Value, &str); 3] = [
        (path::generate_statement, json!({}), "GENERATED"),
        (
            path::send_statement,
            json!({ "deliveredVia": "PRINT" }),
            "SENT",
        ),
        (
            path::write_off_statement,
            json!({ "reason": "Uncollectable." }),
            "WRITTEN_OFF",
        ),
    ];
    let ways = [
        ("DRAFT", "GENERATED"),
        ("GENERATED", "SENT"),
        ("SENT", "PAID, VOID, WRITTEN_OFF"),
        ("PAID", "nothing"),
        ("VOID", "nothing"),
        ("WRITTEN_OFF", "nothing"),
    ];
    for (from, open) in ways {
        for (address, body, to) in &steps {
            let statement = statement(&demo, patient, json!({ "status": from })).await;
            let answer = biller.post(&address(statement.id), body).await;
            let now = json!(row::<Statement>(&demo, statement.id).await.status);
            if open.split(", ").any(|state| state == *to) {
                assert_eq!(answer.status, 200, "{from} to {to}: {answer}");
                assert_eq!(now, *to);
            } else {
                let sentence =
                    format!("A statement in {from} cannot move to {to}. It can move to: {open}.");
                let issue = ("status".to_owned(), format!("expected one of {open}"));
                assert_eq!(refusal(&answer), (409, sentence, vec![issue]));
                assert_eq!(now, from);
            }
        }
    }
}

/// The dates come from the practice and not from whoever sends the notices, so a job that runs every
/// night asks a patient three times and not ninety times.
#[tokio::test]
async fn reminders_go_out_a_month_apart_until_there_are_no_more() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let id = statement(&demo, patient, json!({ "status": "GENERATED" }))
        .await
        .id;
    let itself = Filter::default().is("id", id);
    let by_mail = json!({ "deliveredVia": "EMAIL" });
    for cycle in 1..=3 {
        let answer = biller.post(&path::send_notice(id), &by_mail).await;
        assert_eq!(answer.status, 200, "{cycle}: {answer}");
        let reminded: StatementAnswer = answer.json().unwrap();
        assert_eq!(
            (reminded.dunning_cycle, reminded.status),
            (cycle, StatementStatus::Sent)
        );
        assert_eq!(reminded.delivered_via, Some(StatementDelivery::Email));
        assert!(just_now(reminded.last_notice_at.unwrap()));
        if cycle == 3 {
            break;
        }
        for days in [0, 29] {
            let last = days_ago(days);
            alter::<Statement>(&demo, &itself, json!({ "lastNoticeAt": last })).await;
            let answer = biller.post(&path::send_notice(id), &by_mail).await;
            let due = Instant::from(*last + jiff::SignedDuration::from_hours(24 * 30));
            let sentence = format!("The next notice is not due until {due}.");
            assert_eq!(refusal(&answer), (409, sentence, vec![]));
            assert_eq!(row::<Statement>(&demo, id).await.dunning_cycle, cycle);
        }
        alter::<Statement>(&demo, &itself, json!({ "lastNoticeAt": days_ago(30) })).await;
    }
    alter::<Statement>(&demo, &itself, json!({ "lastNoticeAt": days_ago(300) })).await;
    let answer = biller.post(&path::send_notice(id), &by_mail).await;
    let sentence = "Every notice in the policy has been sent. Write it off or escalate it.";
    assert_eq!(refusal(&answer), (409, sentence.to_owned(), vec![]));
    assert_eq!(row::<Statement>(&demo, id).await.dunning_cycle, 3);
}

/// Otherwise a job that is wrong about the number could send a patient the last warning first.
#[tokio::test]
async fn whoever_sends_a_reminder_cannot_say_which_one_it_is() {
    let demo = practice().await;
    let before = sent(&demo, patient(&demo).await, 30, json!({})).await;
    let biller = demo.signed_in_as("biller");
    for choice in [
        json!({ "dunningCycle": 3 }),
        json!({ "lastNoticeAt": days_ago(0) }),
    ] {
        let mut body = json!({ "deliveredVia": "EMAIL" });
        body.as_object_mut()
            .unwrap()
            .extend(choice.as_object().unwrap().clone());
        let answer = biller.post(&path::send_notice(before.id), &body).await;
        assert_eq!(answer.status, 422, "{answer}");
    }
    assert_eq!(row::<Statement>(&demo, before.id).await, before);
}

#[tokio::test]
async fn a_reminder_is_about_what_is_owed_by_now() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let remind = async |id: Uuid, cents: Option<i32>| {
        let mut body = json!({ "deliveredVia": "PORTAL" });
        if let Some(cents) = cents {
            body["balanceCents"] = json!(cents);
        }
        biller.post(&path::send_notice(id), &body).await
    };
    let less = sent(&demo, patient, 30, json!({})).await.id;
    let answer = remind(less, Some(450)).await;
    assert_eq!(answer.json::<StatementAnswer>().unwrap().balance_cents, 450);
    let as_before = sent(&demo, patient, 30, json!({})).await.id;
    let answer = remind(as_before, None).await;
    assert_eq!(
        answer.json::<StatementAnswer>().unwrap().balance_cents,
        2_500
    );

    let nothing = "There is no balance owed.";
    for (balance, now) in [(2_500, Some(0)), (2_500, Some(-100)), (0, None)] {
        let before = sent(&demo, patient, 30, json!({ "balanceCents": balance })).await;
        let answer = remind(before.id, now).await;
        assert_eq!(refusal(&answer), (409, nothing.to_owned(), vec![]));
        assert_eq!(row::<Statement>(&demo, before.id).await, before);
    }
    let last = json!({ "dunningCycle": 3, "balanceCents": 1 });
    let last = sent(&demo, patient, 300, last).await.id;
    assert_eq!(
        remind(last, Some(100_000)).await.status,
        409,
        "however much it is by now"
    );
}

/// The patient gets one letter, although two people pressed the button.
#[tokio::test]
async fn at_the_same_moment_a_patient_is_reminded_once() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let (one, other) = (demo.signed_in_as("biller"), demo.signed_in_as("biller"));
    let address = path::send_notice(sent(&demo, patient, 30, json!({})).await.id);
    let by_mail = json!({ "deliveredVia": "EMAIL" });
    let (first, second) =
        tokio::join!(one.post(&address, &by_mail), other.post(&address, &by_mail));
    let mut statuses = [first.status, second.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409], "{first}\n{second}");
    let of_them = Filter::default().is("patientId", patient);
    let [statement] = demo
        .rows::<Statement>(&of_them)
        .await
        .unwrap()
        .try_into()
        .unwrap();
    assert_eq!(statement.dunning_cycle, 2);
}

#[tokio::test]
async fn only_what_is_being_chased_is_reminded_of() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let by_mail = json!({ "deliveredVia": "EMAIL" });
    let ways = [
        ("DRAFT", 409),
        ("GENERATED", 200),
        ("SENT", 200),
        ("PAID", 409),
        ("VOID", 409),
    ];
    for (status, expected) in ways.into_iter().chain([("WRITTEN_OFF", 409)]) {
        let before = sent(&demo, patient, 30, json!({ "status": status })).await;
        let answer = biller.post(&path::send_notice(before.id), &by_mail).await;
        assert_eq!(answer.status, expected, "{status}: {answer}");
        if expected == 409 {
            let sentence = format!("A statement in {status} is not on a dunning schedule.");
            assert_eq!(answer.problem().unwrap().detail, sentence);
            assert_eq!(row::<Statement>(&demo, before.id).await, before);
        }
    }
}

/// How old a debt is counts from the day the patient had the first letter. If it started again with
/// every letter, the debt somebody has been reminded of three times would look like the newest there is.
#[tokio::test]
async fn a_reminder_does_not_make_a_debt_younger() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let by_mail = json!({ "deliveredVia": "SMS" });
    let before = sent(&demo, patient, 45, json!({})).await;
    let answer = biller.post(&path::send_notice(before.id), &by_mail).await;
    let reminded: StatementAnswer = answer.json().unwrap();
    assert_eq!(reminded.delivered_at, before.delivered_at);
    assert_eq!(reminded.delivered_via, Some(StatementDelivery::Sms));
    assert!(reminded.last_notice_at > before.last_notice_at);

    let never_sent = statement(&demo, patient, json!({ "status": "GENERATED" })).await;
    let answer = biller
        .post(&path::send_notice(never_sent.id), &by_mail)
        .await;
    let reminded: StatementAnswer = answer.json().unwrap();
    assert_eq!(
        reminded.delivered_at, reminded.last_notice_at,
        "this was the first letter"
    );
}

#[tokio::test]
async fn a_balance_on_hold_is_left_alone_until_the_day_that_was_agreed() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let by_mail = json!({ "deliveredVia": "EMAIL" });
    let before = sent(&demo, patient, 30, json!({})).await;
    let hold = async |until: Instant| {
        let body = json!({ "reason": "Disputed by the patient.", "until": until });
        biller.post(&path::hold_statement(before.id), &body).await
    };

    let until = days_ago(-14);
    let answer = hold(until).await;
    assert_eq!(answer.status, 200, "{answer}");
    let held: StatementAnswer = answer.json().unwrap();
    let expected = StatementAnswer {
        hold_until: Some(until),
        hold_reason: Some("Disputed by the patient.".to_owned()),
        updated_at: held.updated_at,
        ..StatementAnswer::from(before.clone())
    };
    assert_eq!(
        held, expected,
        "it is still owed, and nothing else about it changed"
    );
    let answer = biller.post(&path::send_notice(before.id), &by_mail).await;
    let sentence = format!("This balance is on hold until {until}.");
    assert_eq!(refusal(&answer), (409, sentence, vec![]));

    assert_eq!(
        hold(days_ago(0)).await.status,
        200,
        "an agreement can end early"
    );
    let answer = biller.post(&path::send_notice(before.id), &by_mail).await;
    assert_eq!(answer.status, 200, "{answer}");
}

#[tokio::test]
async fn what_is_over_cannot_be_put_on_hold() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let hold = json!({ "reason": "Disputed by the patient.", "until": days_ago(-14) });
    let ways = [
        ("DRAFT", 200),
        ("GENERATED", 200),
        ("SENT", 200),
        ("PAID", 409),
        ("VOID", 409),
    ];
    for (status, expected) in ways.into_iter().chain([("WRITTEN_OFF", 409)]) {
        let before = statement(&demo, patient, json!({ "status": status })).await;
        let answer = biller.post(&path::hold_statement(before.id), &hold).await;
        assert_eq!(answer.status, expected, "{status}: {answer}");
        if expected == 409 {
            let sentence = format!("A statement in {status} is not being chased.");
            assert_eq!(answer.problem().unwrap().detail, sentence);
            assert_eq!(row::<Statement>(&demo, before.id).await, before);
        }
    }
    let waiting = statement(&demo, patient, json!({})).await.id;
    let no_reason = json!({ "reason": "", "until": days_ago(-14) });
    let (status, _, issues) = refusal(
        &biller
            .post(&path::hold_statement(waiting), &no_reason)
            .await,
    );
    assert_eq!((status, issues[0].0.as_str()), (422, "reason"));
}

#[tokio::test]
async fn whoever_gives_up_a_debt_says_why() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let before = sent(&demo, patient, 100, json!({})).await;
    let address = path::write_off_statement(before.id);
    let (status, _, issues) = refusal(&biller.post(&address, &json!({})).await);
    assert_eq!((status, issues[0].0.as_str()), (422, "reason"));

    let why = json!({ "reason": "Uncollectable after three notices." });
    let answer = biller.post(&address, &why).await;
    assert_eq!(answer.status, 200, "{answer}");
    let given_up: StatementAnswer = answer.json().unwrap();
    let expected = StatementAnswer {
        status: StatementStatus::WrittenOff,
        closed_reason: Some("Uncollectable after three notices.".to_owned()),
        updated_at: given_up.updated_at,
        ..StatementAnswer::from(before)
    };
    assert_eq!(given_up, expected, "what was owed stays on it");
}

#[tokio::test]
async fn patients_see_their_own_statements() {
    let demo = practice().await;
    let (patient, other) = (stranger(&demo).await, stranger(&demo).await);
    let own = statement(&demo, patient, json!({ "status": "SENT" })).await;
    let of_the_other = statement(&demo, other, json!({ "status": "SENT" })).await;
    let portal = in_the_portal(&demo, patient);
    let list: Page<StatementAnswer> = portal.get(path::STATEMENTS).await.json().unwrap();
    let ids: Vec<_> = list.data.iter().map(|statement| statement.id).collect();
    assert!(ids.contains(&own.id) && !ids.contains(&of_the_other.id));
    let of_them = format!("{}?patientId={other}", path::STATEMENTS);
    assert_eq!(
        refusal(&portal.get(&of_them).await),
        (404, "No such patient.".to_owned(), vec![])
    );
    assert_eq!(portal.get(&path::statement(own.id)).await.status, 200);
    let answer = portal.get(&path::statement(of_the_other.id)).await;
    assert_eq!(
        refusal(&answer),
        (404, "No such statement.".to_owned(), vec![])
    );
}

#[tokio::test]
async fn what_happens_to_a_statement_is_written_down() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let biller = demo.signed_in_as("biller");
    let made = biller
        .post(path::STATEMENTS, &bill(patient, &json!({})))
        .await;
    let id = made.json::<StatementAnswer>().unwrap().id;
    let [created] = entries(&demo, "statement.created")
        .await
        .try_into()
        .unwrap();
    assert_eq!(
        (created.target_type.as_str(), created.patient_id),
        ("Statement", Some(patient))
    );
    assert_eq!(created.target_id, Some(id.to_string()));
    let said = noted(&created);
    assert_eq!(
        (
            &said["status"],
            &said["balanceCents"],
            &said["dunningCycle"]
        ),
        (&json!("DRAFT"), &json!(2_500), &json!(0))
    );

    let by_mail = json!({ "deliveredVia": "EMAIL" });
    let hold = json!({ "reason": "Disputed by the patient.", "until": days_ago(0) });
    let why = json!({ "reason": "Uncollectable." });
    for (address, body) in [
        (path::generate_statement(id), json!({})),
        (path::send_statement(id), by_mail.clone()),
        (path::send_notice(id), by_mail),
        (path::hold_statement(id), hold),
        (path::write_off_statement(id), why),
    ] {
        let answer = biller.post(&address, &body).await;
        assert_eq!(answer.status, 200, "{answer}");
    }
    let updated = entries(&demo, "statement.updated").await;
    assert!(
        updated
            .iter()
            .all(|entry| entry.patient_id == Some(patient))
    );
    assert!(
        updated
            .iter()
            .all(|entry| entry.actor_id == biller.user.to_string())
    );
    let said: Vec<_> = updated.iter().map(noted).collect();
    let moved = |fields: Value, from: &str, to: &str| json!({ "fields": fields, "statusFrom": from, "statusTo": to });
    let expected = [
        moved(json!(["status", "generatedAt"]), "DRAFT", "GENERATED"),
        moved(
            json!(["status", "deliveredVia", "deliveredAt"]),
            "GENERATED",
            "SENT",
        ),
        json!({ "fields": ["status", "dunningCycle", "lastNoticeAt", "deliveredVia"] }),
        json!({ "fields": ["holdUntil", "holdReason"] }),
        moved(json!(["status", "closedReason"]), "SENT", "WRITTEN_OFF"),
    ];
    assert_eq!(said, expected);
}

/// Whoever looks at a list has looked at everybody on it, and the trail can be asked who looked at one
/// of them.
#[tokio::test]
async fn looking_at_a_list_is_written_down_once_with_everybody_on_it() {
    let demo = practice().await;
    let patient = patient(&demo).await;
    let rows = [
        statement(&demo, patient, json!({})).await.id,
        statement(&demo, patient, json!({})).await.id,
    ];
    let biller = demo.signed_in_as("biller");
    let address = format!("{}?patientId={patient}", path::STATEMENTS);
    assert_eq!(biller.get(&address).await.status, 200);
    let [read] = entries(&demo, "phi.read").await.try_into().unwrap();
    assert_eq!(read.patient_id, Some(patient));
    let said = noted(&read);
    assert_eq!(said["targetCount"], 2);
    let mut targets: Vec<_> = said["targets"].as_array().unwrap().clone();
    targets.sort_by_key(ToString::to_string);
    let mut expected: Vec<_> = rows
        .iter()
        .map(|id| json!({ "type": "Statement", "id": id, "patientId": patient }))
        .collect();
    expected.sort_by_key(ToString::to_string);
    assert_eq!(targets, expected);
}
