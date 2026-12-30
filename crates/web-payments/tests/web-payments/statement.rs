//! One statement: what the patient reads, sending it, putting it on hold and giving it up.

use openrunic_api_payments::path;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::tables::financial::{Statement, StatementDelivery, StatementStatus};
use serde_json::{Value, json};

use crate::support::{
    NOBODY, NOT_DONE, Office, markup, office, office_today, print_button, written,
};

const STATEMENTS: &str = "/billing/statements";
const SEND: &str = "Send statement";

/// Somebody who has opened this statement from the list.
async fn reading(office: &Office, statement: &Statement) -> Visitor {
    office
        .at(&format!("{STATEMENTS}?statement={}", statement.id))
        .await
}

#[tokio::test]
async fn a_statement_is_read_the_way_the_patient_reads_it() {
    let office = office_today().await;
    let mut visitor = office.at(STATEMENTS).await;
    visitor
        .press("Preview statement for Fakeley, Syntheta")
        .await;
    let statement = visitor.find(Role::Dialog.named("Statement for Syntheta Fakeley"));
    statement.says("OR-100702, first notice, 1 sent");
    statement.says("Your insurance paid $0.00. Your share is $78.00.");
    let visits = visitor.find(Role::Table.named("Statement lines")).rows();
    assert_eq!(visits.len(), 1);
    assert_eq!(
        visits[0][..3],
        [
            written(office.day(-61)).as_str(),
            "Ear wax removal",
            "78.00 US dollars"
        ]
    );
    statement.says("You have paid 45.00 US dollars Balance due 33.00 US dollars");
    statement.says("Mobile +1 555 0142 612");
    statement.says("Patient portal Statements arrive there");
    statement.says(&format!("Last statement {}", written(office.day(-15))));
    statement.says(&format!("Next notice {}", written(office.day(15))));
    assert!(!visitor.address().contains("Fakeley"));

    visitor.press(Role::Link.named("Close")).await;
    visitor.finds_no(Role::Dialog);
    assert_eq!(visitor.address(), STATEMENTS);
}

/// The service on it goes out on a claim. Until the insurer has decided the statement says what it said.
#[tokio::test]
async fn a_statement_goes_on_asking_for_what_waits_for_an_insurer() {
    let office = office().await;
    let statement = office.statement(3_300).await;
    let [told, _] = office.charges_more_since(&statement).await;
    office.claims(&[told]).await;
    let visitor = reading(&office, &statement).await;
    let read = visitor.find(Role::Dialog);
    // The vaccine for 10 dollars came in later.
    read.says("Your share is $88.00.");
    read.says("You have paid 45.00 US dollars Balance due 33.00 US dollars");
}

#[tokio::test]
async fn sending_a_statement_records_how_the_patient_gets_it() {
    let office = office_today().await;
    let statement = office.statement(3_800).await;
    let mut visitor = reading(&office, &statement).await;
    visitor.sees("OR-100482, no statement sent, 0 sent");
    visitor.press(SEND).await;
    // Nothing lies over what the page has to say.
    visitor.finds_no(Role::Dialog);
    visitor.sees("Statement sent to Tess Patientsson");
    visitor.sees("It is in the patient portal now.");
    let sent = office.now(statement.id).await;
    assert_eq!(sent.status, StatementStatus::Sent);
    assert_eq!(sent.delivered_via, Some(StatementDelivery::Portal));
    // That was the first notice, and the second one has to wait.
    assert_eq!(sent.dunning_cycle, 1);
    let visitor = reading(&office, &statement).await;
    visitor.sees("OR-100482, first notice, 1 sent");
    visitor.sees(&format!("Next notice {}", written(office.day(30))));
    assert!(visitor.find(SEND).is_disabled());
}

#[tokio::test]
async fn a_notice_goes_out_about_a_statement_that_was_sent_long_ago() {
    let office = office_today().await;
    let statement = office.statement(8_450).await;
    let mut visitor = reading(&office, &statement).await;
    // It went out once, without being a notice.
    visitor.sees("OR-100482, statement sent, 1 sent");
    visitor.sees("Next notice Due now");
    visitor.press(SEND).await;
    let noticed = office.now(statement.id).await;
    assert_eq!(noticed.dunning_cycle, 1);
    reading(&office, &statement)
        .await
        .sees("first notice, 1 sent");
}

#[tokio::test]
async fn whoever_has_no_portal_gets_it_by_post() {
    let office = office_today().await;
    let statement = office.statement(1_400).await;
    office.takes_portal_from(statement.patient_id).await;
    let mut visitor = reading(&office, &statement).await;
    visitor.sees("Patient portal No access, so statements are printed");
    visitor.press(SEND).await;
    visitor.sees("Print it and send it by post.");
    let sent = office.now(statement.id).await;
    assert_eq!(sent.delivered_via, Some(StatementDelivery::Print));
    // The message leads back to it, because somebody has to print it now.
    visitor.press(Role::Link.named("Open the statement")).await;
    visitor.find(Role::Dialog.named("Statement for Fictitia Notreal"));
    assert!(print_button(&mut visitor).await.contains("Print statement"));
}

#[tokio::test]
async fn what_is_not_due_cannot_be_sent_and_the_page_says_until_when() {
    let office = office_today().await;
    let statement = office.statement(3_300).await;
    let visitor = reading(&office, &statement).await;
    let send = visitor.find(SEND);
    assert!(send.is_disabled());
    let day = written(office.day(15));
    assert_eq!(
        send.description(),
        format!("The next notice is not due until {day}.")
    );
}

#[tokio::test]
async fn a_balance_is_put_on_hold_until_a_day_and_for_a_reason() {
    let office = office_today().await;
    let statement = office.statement(3_800).await;
    let mut visitor = reading(&office, &statement).await;
    visitor.press("Put on hold").await;
    visitor.find(Role::AlertDialog.named("Put this balance on hold?"));
    assert!(
        visitor.address().ends_with("step=ask-hold"),
        "{}",
        visitor.address()
    );
    let day = "Choose a day after today.";
    for until in [
        String::new(),
        office.day(0).to_string(),
        office.day(-1).to_string(),
    ] {
        visitor.fill("Until", &until);
        visitor.press("Put on hold").await;
        assert_eq!(visitor.status(), 422);
        assert_eq!(
            visitor.find("Until").mistake().as_deref(),
            Some(day),
            "{until}"
        );
        let why = visitor.find("Why it is on hold").mistake();
        assert_eq!(
            why.as_deref(),
            Some("Say why. The reason stays with the statement.")
        );
    }
    let until = office.day(20);
    visitor.fill("Until", &until.to_string());
    visitor.fill("Why it is on hold", "Waiting for the second insurer");
    visitor.press("Put on hold").await;
    visitor.finds_no(Role::AlertDialog);
    let day = written(until);
    visitor.sees(&format!("On hold until {day}"));
    let held = office.now(statement.id).await;
    assert_eq!(
        held.hold_reason.as_deref(),
        Some("Waiting for the second insurer")
    );
    assert_eq!(
        held.hold_until.unwrap().to_string(),
        format!("{until}T00:00:00.000Z")
    );
    let visitor = reading(&office, &statement).await;
    visitor.sees(&format!(
        "On hold Until {day}: Waiting for the second insurer"
    ));
    let send = visitor.find(SEND);
    assert!(send.is_disabled());
    assert_eq!(
        send.description(),
        format!("This balance is on hold until {day}.")
    );
    // When that day begins it is over.
    office.server.is_at(*held.hold_until.unwrap());
    let visitor = reading(&office, &statement).await;
    visitor.does_not_see("On hold Until");
}

#[tokio::test]
async fn a_balance_is_given_up_with_a_reason_and_leaves_the_list() {
    let office = office().await;
    let statement = office.statement(31_000).await;
    let mut visitor = reading(&office, &statement).await;
    visitor.press("Write off").await;
    let question = visitor.find(Role::AlertDialog.named("Write this balance off?"));
    question.says("The practice stops asking Dummonde Stubbins for $310.00.");
    visitor.press("Write off").await;
    assert_eq!(visitor.status(), 422);
    let says = "Say why. The reason stays with the statement.";
    assert_eq!(
        visitor.find("Why it is written off").mistake().as_deref(),
        Some(says)
    );

    visitor.fill("Why it is written off", "Agreed with the practice manager");
    visitor.press("Write off").await;
    visitor.sees("$310.00 written off");
    visitor.finds_no(Role::Dialog);
    visitor.finds_no("Select Stubbins, Dummonde");
    let closed = office.now(statement.id).await;
    assert_eq!(closed.status, StatementStatus::WrittenOff);
    assert_eq!(
        closed.closed_reason.as_deref(),
        Some("Agreed with the practice manager")
    );

    // It can still be read, and nothing can be done about it any more.
    for step in ["ask-write-off", "ask-hold"] {
        let there = format!("{STATEMENTS}?statement={}&step={step}", statement.id);
        visitor.open(&there).await;
        visitor.finds_no(Role::AlertDialog);
        assert_eq!(visitor.find(SEND).description(), "This statement is closed");
        visitor.finds_no("Put on hold");
    }
}

#[tokio::test]
async fn an_address_never_changes_anything() {
    let office = office().await;
    let statement = office.statement(3_800).await;
    for step in ["send", "hold", "write-off", "run"] {
        let mut visitor = reading(&office, &statement).await;
        visitor
            .open(&format!(
                "{STATEMENTS}?statement={}&step={step}",
                statement.id
            ))
            .await;
        assert_eq!(visitor.status(), 200, "{step}");
    }
    assert_eq!(
        office.now(statement.id).await.updated_at,
        statement.updated_at
    );
}

#[tokio::test]
async fn a_statement_that_somebody_else_has_sent_is_not_sent_twice() {
    let office = office_today().await;
    let statement = office.statement(3_800).await;
    let mut first = reading(&office, &statement).await;
    let mut second = reading(&office, &statement).await;
    first.press(SEND).await;
    let sent = office.now(statement.id).await;
    second.press(SEND).await;
    assert_eq!(second.status(), 422);
    second.sees("The next notice is not due until");
    assert_eq!(office.now(statement.id).await.updated_at, sent.updated_at);
}

#[tokio::test]
async fn words_and_ticks_are_still_there_after_a_look_at_a_statement() {
    let office = office().await;
    let mut visitor = office.at(STATEMENTS).await;
    visitor.fill("Search balances", "e");
    visitor.press_enter("Search balances").await;
    visitor.tick("Select Notreal, Fictitia");
    visitor
        .press("Preview statement for Fakeley, Syntheta")
        .await;
    visitor.find(Role::Dialog.named("Statement for Syntheta Fakeley"));
    visitor.press("Put on hold").await;
    visitor.find(Role::AlertDialog.named("Put this balance on hold?"));
    visitor.press("Cancel").await;
    visitor.find(Role::Dialog.named("Statement for Syntheta Fakeley"));
    visitor.press("Close").await;
    visitor.finds_no(Role::Dialog);
    assert!(visitor.find("Select Notreal, Fictitia").is_on());
    assert!(!visitor.find("Select Fakeley, Syntheta").is_on());
    assert_eq!(visitor.find("Search balances").value(), "e");
}

#[tokio::test]
async fn a_balance_that_its_visits_do_not_explain_says_so() {
    let office = office().await;
    let statement = office.statement(3_300).await;
    let more = json!({ "balanceCents": 7_300 });
    let patched = office
        .demo
        .signed_in_as("biller")
        .patch(&path::statement(statement.id), &more)
        .await;
    assert_eq!(patched.status, 200);
    let visitor = reading(&office, &statement).await;
    visitor.sees("These visits come to $33.00, and the statement says $73.00.");
}

#[tokio::test]
async fn what_the_api_refuses_stands_in_the_dialog_with_what_was_typed() {
    let office = office().await;
    let statement = office.statement(3_800).await;
    let mut visitor = office.server.signed_in("front-desk");
    visitor
        .open(&format!(
            "{STATEMENTS}?statement={}&step=ask-hold",
            statement.id
        ))
        .await;
    visitor.fill("Until", "2026-09-01");
    visitor.fill("Why it is on hold", "Waiting for the second insurer");
    visitor.press("Put on hold").await;
    assert_eq!(visitor.status(), 422);
    let question = visitor.find(Role::AlertDialog.named("Put this balance on hold?"));
    question.says("Your role does not include access to this screen.");
    assert_eq!(visitor.find("Until").value(), "2026-09-01");
    assert_eq!(
        visitor.find("Why it is on hold").value(),
        "Waiting for the second insurer"
    );
}

/// Somebody who has typed until when a balance is on hold, and why.
async fn holding(office: &Office, statement: &Statement, days: i64, why: &str) -> Visitor {
    let mut visitor = reading(office, statement).await;
    visitor.press("Put on hold").await;
    visitor.fill("Until", &office.day(days).to_string());
    visitor.fill("Why it is on hold", why);
    visitor
}

#[tokio::test]
async fn what_was_typed_is_still_there_when_something_did_not_come() {
    let office = office_today().await;
    let statement = office.statement(3_800).await;
    let (this, list) = (path::statement(statement.id), path::WORKLIST.to_owned());
    for away in [vec![&this], vec![&this, &list]] {
        let why = "Waiting for the second insurer";
        let mut visitor = holding(&office, &statement, 20, why).await;
        let biller = office.demo.signed_in_as("biller");
        for address in &away {
            office.api.is_silent("GET", address);
        }
        visitor.press("Put on hold").await;
        visitor.finds_no("Why it is on hold");
        visitor.sees(NOT_DONE);
        for address in &away {
            let there: Value = serde_json::from_str(&biller.get(address).await.text()).unwrap();
            office.api.answers("GET", address, &there);
        }
        visitor.press(Role::Button.named("Try again")).await;
        visitor.find(Role::AlertDialog.named("Put this balance on hold?"));
        assert_eq!(visitor.find("Until").value(), office.day(20).to_string());
        assert_eq!(visitor.find("Why it is on hold").value(), why);
        // It has only asked once more.
        assert_eq!(office.now(statement.id).await.hold_until, None);
    }
}

/// The page looks at everything once more before it is drawn, and by then it may all be there again.
#[tokio::test]
async fn whoever_decides_is_told_when_nothing_became_of_it() {
    let office = office_today().await;
    let statement = office.statement(8_450).await;
    let (this, list) = (path::statement(statement.id), path::WORKLIST.to_owned());
    let (until, why) = (office.day(20).to_string(), "Waiting for the second insurer");
    let hold = [("Until", until.as_str()), ("Why it is on hold", why)];
    let write_off = [("Why it is written off", why)];
    let drawer = Role::Dialog.named("Statement for Tess Patientsson");
    for (press, place, typed, away) in [
        (
            "Put on hold",
            Role::AlertDialog.named("Put this balance on hold?"),
            &hold[..],
            &this,
        ),
        (
            "Write off",
            Role::AlertDialog.named("Write this balance off?"),
            &write_off[..],
            &this,
        ),
        (SEND, drawer, &[][..], &this),
        (SEND, drawer, &[][..], &list),
    ] {
        let mut visitor = reading(&office, &statement).await;
        if press != SEND {
            visitor.press(press).await;
        }
        for (field, text) in typed {
            visitor.fill(*field, text);
        }
        office.api.says_once("GET", away, 503, &json!({}));
        visitor.press(press).await;
        assert_eq!(visitor.status(), 422, "{press}, without {away}");
        visitor.find(place).says(NOT_DONE);
        for (field, text) in typed {
            assert_eq!(visitor.find(*field).value(), *text);
        }
        let now = office.now(statement.id).await;
        assert_eq!(now.updated_at, statement.updated_at, "{press}");
    }
}

/// What they decided is the same in one way or the other, and still not the same.
#[tokio::test]
async fn somebody_elses_hold_is_not_replaced_without_a_word() {
    for (days, why) in [
        (20, "Pays on Friday"),
        (10, "Waiting for the second insurer"),
    ] {
        let office = office_today().await;
        let statement = office.statement(3_800).await;
        let mut first = holding(&office, &statement, 10, "Pays on Friday").await;
        let mut second = holding(&office, &statement, days, why).await;
        first.press("Put on hold").await;
        second.press("Put on hold").await;
        assert_eq!(second.status(), 422);
        let question = second.find(Role::AlertDialog.named("Put this balance on hold?"));
        question.says("Somebody has changed this statement since you opened it.");
        let day = written(office.day(10));
        question.says(&format!("On hold Until {day}: Pays on Friday"));
        let held = async || {
            let now = office.now(statement.id).await;
            (now.hold_until.unwrap().day(), now.hold_reason.unwrap())
        };
        assert_eq!(
            held().await,
            (office.day(10).into(), "Pays on Friday".to_owned())
        );
        // They have seen it now, and what they typed is still there.
        second.press("Put on hold").await;
        second.sees(&format!("On hold until {}", written(office.day(days))));
        assert_eq!(held().await, (office.day(days).into(), why.to_owned()));
    }
}

#[tokio::test]
async fn whoever_writes_off_second_is_not_told_that_their_reason_was_recorded() {
    let office = office().await;
    let statement = office.statement(31_000).await;
    let mut both = [
        reading(&office, &statement).await,
        reading(&office, &statement).await,
    ];
    for (visitor, why) in both.iter_mut().zip(["Agreed with the manager", "Too old"]) {
        visitor.press("Write off").await;
        visitor.fill("Why it is written off", why);
    }
    let [first, second] = &mut both;
    first.press("Write off").await;
    first.sees("$310.00 written off");
    second.press("Write off").await;
    second.does_not_see("$310.00 written off");
    second.sees("Somebody has changed this statement since you opened it.");
    let reason = office.now(statement.id).await.closed_reason;
    assert_eq!(reason.as_deref(), Some("Agreed with the manager"));
}

#[tokio::test]
async fn whoever_presses_twice_decides_once_and_is_told_that_it_is_done() {
    let office = office_today().await;
    let statement = office.statement(31_000).await;
    let mut visitor = holding(&office, &statement, 10, "Pays on Friday").await;
    visitor.press_twice("Put on hold").await;
    visitor.finds_no(Role::AlertDialog);
    visitor.sees(&format!("On hold until {}", written(office.day(10))));

    let mut visitor = reading(&office, &statement).await;
    visitor.press("Write off").await;
    visitor.fill("Why it is written off", "Agreed with the practice manager");
    visitor.press_twice("Write off").await;
    visitor.finds_no(Role::AlertDialog);
    visitor.sees("$310.00 written off");
}

#[tokio::test]
async fn a_statement_that_does_not_exist_has_no_page() {
    let office = office().await;
    let visitor = office.at(&format!("{STATEMENTS}?statement={NOBODY}")).await;
    assert_eq!(visitor.status(), 404);
    // Nor has one that is gone when somebody decides about it.
    let statement = office.statement(31_000).await;
    let mut visitor = reading(&office, &statement).await;
    visitor.press("Write off").await;
    visitor.fill("Why it is written off", "Too old");
    let address = path::statement(statement.id);
    office.api.says("GET", &address, 404, &json!({}));
    visitor.press("Write off").await;
    assert_eq!(visitor.status(), 404);
}

/// The worklist has only what something is owed on.
#[tokio::test]
async fn a_statement_that_is_settled_says_so() {
    let office = office().await;
    let nothing = json!({ "items": [], "total": 0 });
    office.api.answers("GET", path::WORKLIST, &nothing);
    let mut visitor = reading(&office, &office.statement(31_000).await).await;
    let says = "Nothing is owed on this statement.";
    assert_eq!(visitor.find(SEND).description(), says);
    // What is due stands out among the sums.
    assert_eq!(
        markup(&mut visitor)
            .await
            .matches("or-money--total")
            .count(),
        1
    );
}

#[tokio::test]
async fn a_draft_can_be_read_and_not_be_sent() {
    let office = office().await;
    let patient = office.statement(1_400).await.patient_id;
    let draft = json!({ "patientId": patient, "balanceCents": 700 });
    let made = office.demo.signed_in_as("biller");
    let made = made.post(path::STATEMENTS, &draft).await;
    assert_eq!(made.status, 201, "{}", made.text());
    let visitor = reading(&office, &office.statement(700).await).await;
    visitor.sees("no statement sent, 0 sent");
    let send = visitor.find(SEND);
    assert!(send.is_disabled());
    let says = "This statement is a draft that nobody has generated yet.";
    assert_eq!(send.description(), says);
}

#[tokio::test]
async fn a_reason_that_is_too_long_is_said_beside_it() {
    let office = office_today().await;
    let statement = office.statement(31_000).await;
    let said = Some("This reason is too long. There is room for 500 characters.");
    let long = "x".repeat(501);
    let mut visitor = holding(&office, &statement, 10, &long).await;
    visitor.press("Put on hold").await;
    let mistake = visitor.find("Why it is on hold").mistake();
    assert_eq!(mistake.as_deref(), said);
    let mut visitor = reading(&office, &statement).await;
    visitor.press("Write off").await;
    visitor.fill("Why it is written off", &long);
    visitor.press("Write off").await;
    let mistake = visitor.find("Why it is written off").mistake();
    assert_eq!(mistake.as_deref(), said);
}
