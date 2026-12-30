//! Taking a payment.

use std::collections::BTreeSet;
use std::time::Duration;

use openrunic_api_payments::path;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::financial::{
    ChargeItem, Claim, PaymentAllocation, PaymentMethod, PaymentSource, PaymentStatus, Statement,
};
use openrunic_database::tables::registration::Coverage;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Office, office, print_button, stand_in};

const PAYMENTS: &str = "/billing/payments";
const TAKE: &str = "Take payment";
const OLDEST: &str = "Allocate oldest first";
const FAKELEY: &str = "Fakeley, Syntheta $33.00";
const FIRST: &str = "Amount allocated to the visit on 14 Apr 2026";
const SECOND: &str = "Amount allocated to the visit on 28 Apr 2026";

/// Chooses who is paying, and waits for their visits.
async fn choose(visitor: &mut Visitor, payer: &str) {
    visitor.choose("Patient", payer);
    visitor.leave("Patient").await;
}

/// The two amounts of the account that is chosen when the page opens.
fn allocated(visitor: &Visitor) -> [String; 2] {
    [FIRST, SECOND].map(|field| visitor.find(field).value())
}

#[tokio::test]
async fn the_desk_opens_on_whoever_owes_the_most() {
    let visitor = office().await.at(PAYMENTS).await;
    visitor.find(Role::Heading.named("Payments"));
    visitor.sees("Take a payment, apply it to the visits it pays for, and issue the receipt.");
    let patients = visitor.find("Patient");
    assert_eq!(patients.chosen(), "Stubbins, Dummonde $310.00");
    let names: Vec<_> = patients
        .all(Role::Option)
        .iter()
        .map(|option| option.name())
        .collect();
    assert_eq!(
        names,
        [
            "Stubbins, Dummonde $310.00",
            "Sandboxer, Prototypo $165.00",
            "Redactor, Anonyma $145.00",
            "Patientsson, Tess $122.50",
            "Testperson, Exampla $75.00",
            "Nullsson, Placeholder $60.00",
            FAKELEY,
            "Mockford, Sampleton $25.00",
            "Notreal, Fictitia $14.00",
        ]
    );
    visitor.sees("OR-100866");
    visitor.sees("Balance $310.00");
    let visits = visitor.find(Role::Table.named("Open visits")).rows();
    assert_eq!(visits.len(), 2);
    assert_eq!(visits[0][..2], ["14 Apr 2026", "Deep cleaning of a wound"]);
    assert_eq!(visits[1][..2], ["28 Apr 2026", "Heart tracing with report"]);
    assert!(visits[0][2].contains("214.00") && visits[1][2].contains("96.00"));
    // The caret is where a desk starts, once somebody asks for it.
    visitor.find(Role::Heading.named("Who is paying"));
    visitor.find(Role::Group.named("Payment method"));
}

#[tokio::test]
async fn nothing_can_be_taken_until_all_of_it_is_for_a_visit() {
    let office = office().await;
    let mut visitor = office.at(PAYMENTS).await;
    assert!(visitor.find(TAKE).is_disabled());
    visitor.sees("Still to allocate");

    visitor.fill("Amount", "20");
    visitor.leave("Amount").await;
    assert!(visitor.find(TAKE).is_disabled());
    visitor.sees("$20.00");

    // More than there is, is wrong and not only worth a warning.
    visitor.fill(FIRST, "25");
    visitor.leave(FIRST).await;
    assert!(visitor.find(TAKE).is_disabled());
    visitor.sees("Over-allocated");
    visitor.sees("($5.00)");

    visitor.fill(FIRST, "20");
    visitor.leave(FIRST).await;
    assert!(!visitor.find(TAKE).is_disabled());
    visitor.sees("Fully allocated");
    visitor.sees("Every amount is applied to a visit.");
}

#[tokio::test]
async fn the_oldest_visit_is_paid_first_and_none_gets_more_than_is_open_on_it() {
    let mut visitor = office().await.at(PAYMENTS).await;
    for (amount, divided) in [
        ("100", ["100", "0"]),
        ("214", ["214", "0"]),
        ("250.55", ["214", "36.55"]),
        ("310", ["214", "96"]),
        ("9999", ["214", "96"]),
    ] {
        visitor.fill("Amount", amount);
        visitor.press(OLDEST).await;
        assert_eq!(allocated(&visitor), divided, "{amount}");
        assert_eq!(visitor.find("Amount").value(), amount);
        assert_eq!(visitor.find(TAKE).is_disabled(), amount == "9999");
    }
    // What nobody owes stays to be allocated, and is not taken.
    visitor.sees("$9,689.00");

    visitor.press("Clear allocation").await;
    assert_eq!(allocated(&visitor), ["", ""]);
    assert_eq!(visitor.find("Amount").value(), "9999");
}

#[tokio::test]
async fn a_payment_is_divided_to_the_cent() {
    let mut visitor = office().await.at(PAYMENTS).await;
    visitor.fill("Amount", "38.4");
    visitor.fill(FIRST, "12.1");
    visitor.fill(SECOND, "26.3");
    visitor.leave(SECOND).await;
    visitor.sees("Fully allocated");
    assert!(!visitor.find(TAKE).is_disabled());
}

#[tokio::test]
async fn a_payment_pays_the_visits_and_the_statement_and_gives_a_receipt() {
    let office = office().await;
    let statement = office.statement(31_000).await;
    let before = office.payments().await.len();
    let mut visitor = office.at(PAYMENTS).await;
    visitor.fill("Amount", "250");
    visitor.press(OLDEST).await;
    visitor.press(TAKE).await;

    let payments = office.payments().await;
    assert_eq!(payments.len(), before + 1);
    let payment = payments.last().unwrap();
    assert_eq!(payment.patient_id, Some(statement.patient_id));
    assert_eq!(payment.amount_cents, 25_000);
    assert_eq!(payment.source, PaymentSource::Patient);
    assert_eq!(payment.method, PaymentMethod::Card);
    assert_eq!(payment.status, PaymentStatus::Posted);
    assert_eq!(payment.reference, None);
    let allocations = office
        .demo
        .rows::<PaymentAllocation>(&Filter::default())
        .await
        .unwrap();
    let mut parts: Vec<_> = allocations
        .iter()
        .filter(|part| part.payment_id == payment.id)
        .collect();
    parts.sort_by_key(|part| part.amount_cents);
    assert_eq!(
        parts
            .iter()
            .map(|part| part.amount_cents)
            .collect::<Vec<_>>(),
        [3_600, 21_400]
    );
    assert!(
        parts
            .iter()
            .all(|part| part.patient_id == statement.patient_id)
    );
    assert_eq!(office.now(statement.id).await.balance_cents, 6_000);

    // The receipt is the first thing that is there, and it lies over the same account.
    let id = payment.id.simple().to_string().to_uppercase();
    let number = format!("RCP-{}", &id[24..]);
    let receipt = visitor.find(Role::Dialog.named(&format!("Receipt {number}")));
    receipt.says("Dummonde Stubbins");
    receipt.says("OR-100866");
    receipt.says("Amount 250.00 US dollars");
    receipt.says("Captured");
    let paid = visitor
        .find(Role::Table.named("What this payment paid"))
        .rows();
    assert_eq!(paid.len(), 2);
    assert_eq!(paid[0][..2], ["14 Apr 2026", "Deep cleaning of a wound"]);
    assert!(paid[0][2].contains("214.00") && paid[1][2].contains("36.00"));
    assert!(print_button(&mut visitor).await.contains("Print receipt"));

    visitor.press(Role::Link.named("Close")).await;
    visitor.finds_no(Role::Dialog);
    assert_eq!(
        visitor.find("Patient").chosen(),
        "Stubbins, Dummonde $60.00"
    );
    visitor.sees("Balance $60.00");
    assert_eq!(visitor.find("Amount").value(), "");
}

#[tokio::test]
async fn whoever_has_paid_everything_stays_on_the_page_and_has_no_open_visits() {
    let office = office().await;
    let statement = office.statement(3_300).await;
    let mut visitor = office.at(PAYMENTS).await;
    choose(&mut visitor, FAKELEY).await;
    visitor.sees("OR-100702");
    visitor.fill("Amount", "33");
    visitor.press(OLDEST).await;
    visitor.press(TAKE).await;
    visitor.find(Role::Dialog).says("33.00 US dollars");
    visitor.press(Role::Link.named("Close")).await;
    assert_eq!(visitor.find("Patient").chosen(), "Fakeley, Syntheta $0.00");
    visitor.sees("Syntheta Fakeley has no open visits.");
    assert_eq!(office.now(statement.id).await.balance_cents, 0);
    // Who it was is in no address, and in no line of the log.
    assert!(!visitor.address().contains("Fakeley"));
    assert!(!office.server.log().join("\n").contains("Fakeley"));
}

#[tokio::test]
async fn two_statements_of_one_patient_are_paid_together() {
    let office = office().await;
    let (older, newer) = (office.statement(8_450).await, office.statement(3_800).await);
    // Another program may write the three letters of a currency small. It is the same money.
    office.writes_in("usd", newer.id).await;
    let mut visitor = office.at(PAYMENTS).await;
    choose(&mut visitor, "Patientsson, Tess $122.50").await;
    assert_eq!(
        visitor.find(Role::Table.named("Open visits")).rows().len(),
        3
    );
    visitor.fill("Amount", "100");
    visitor.press(OLDEST).await;
    visitor.press(TAKE).await;
    visitor.find(Role::Dialog).says("100.00 US dollars");
    assert_eq!(office.now(older.id).await.balance_cents, 0);
    assert_eq!(office.now(newer.id).await.balance_cents, 2_250);
}

/// Nobody here knows what a dollar is worth in euros, so one payment is never for both.
#[tokio::test]
async fn what_somebody_owes_in_two_currencies_is_paid_one_after_the_other() {
    let office = office().await;
    let (dollars, euros) = (office.statement(8_450).await, office.statement(3_800).await);
    office.writes_in("EUR", euros.id).await;
    let mut visitor = office.at(PAYMENTS).await;
    let hers = |visitor: &Visitor| -> Vec<String> {
        let names = visitor.find("Patient").all(Role::Option).into_iter();
        let names = names.map(|option| option.name());
        names
            .filter(|name| name.starts_with("Patientsson"))
            .collect()
    };
    assert_eq!(hers(&visitor), ["Patientsson, Tess $84.50"]);
    choose(&mut visitor, "Patientsson, Tess $84.50").await;
    visitor.sees("Balance $84.50");
    visitor.fill("Amount", "84.50");
    visitor.press(OLDEST).await;
    visitor.press(TAKE).await;
    visitor.find(Role::Dialog).says("84.50 US dollars");
    assert_eq!(office.now(dollars.id).await.balance_cents, 0);
    assert_eq!(office.now(euros.id).await.balance_cents, 3_800);

    visitor.press(Role::Link.named("Close")).await;
    assert_eq!(hers(&visitor), ["Patientsson, Tess €38.00"]);
    visitor.sees("Balance €38.00");
    visitor.fill("Amount", "38");
    visitor.press(OLDEST).await;
    visitor.press(TAKE).await;
    visitor.find(Role::Dialog).says("38.00 euros");
    assert_eq!(office.payments().await.last().unwrap().currency, "EUR");
    assert_eq!(office.now(euros.id).await.balance_cents, 0);
}

/// Somebody owes as much for one visit in euros as in dollars. While a payment of the euros is being typed, somebody else gives
/// these up. What was typed is not taken in dollars for that.
#[tokio::test]
async fn what_was_typed_in_one_currency_is_not_taken_in_another() {
    let office = office().await;
    let given_up = json!({ "status": "WRITTEN_OFF" });
    let other = office.statement(8_450).await;
    office.changes::<Statement>(other.id, &given_up).await;
    let dollars = office.statement(3_800).await;
    let mut euros = json!(dollars);
    euros["id"] = json!(Uuid::now_v7());
    euros["currency"] = json!("EUR");
    let euros: Statement = office.demo.insert(&euros).await.unwrap();

    let mut visitor = office.at(PAYMENTS).await;
    choose(&mut visitor, "Patientsson, Tess €38.00").await;
    visitor.fill("Amount", "38");
    visitor.press(OLDEST).await;
    office.changes::<Statement>(euros.id, &given_up).await;
    let before = office.payments().await.len();
    visitor.press(TAKE).await;
    assert_eq!(visitor.status(), 422);
    visitor.sees("What Tess Patientsson owes has changed since this page was opened.");
    visitor.sees("Balance $38.00");
    assert_eq!(office.payments().await.len(), before);

    visitor.press(TAKE).await;
    visitor.find(Role::Dialog).says("38.00 US dollars");
    assert_eq!(office.now(dollars.id).await.balance_cents, 0);
}

#[tokio::test]
async fn another_patient_clears_the_amounts_and_keeps_the_method() {
    let mut visitor = office().await.at(PAYMENTS).await;
    visitor.choose("Payment method", "Check");
    visitor.leave("Check").await;
    visitor.fill("Check number", "10442");
    visitor.fill("Amount", "100");
    visitor.press(OLDEST).await;
    choose(&mut visitor, FAKELEY).await;
    assert_eq!(visitor.find("Amount").value(), "");
    assert_eq!(
        visitor
            .find("Amount allocated to the visit on 12 Jun 2026")
            .value(),
        ""
    );
    assert_eq!(visitor.find("Check number").value(), "");
    assert!(visitor.find(Role::Radio.named("Check")).is_on());
}

/// Somebody who counts the cash of a morning types one payment after the other, and says only once that it is cash.
#[tokio::test]
async fn the_method_stays_for_the_next_payment_and_no_name_is_in_the_address() {
    let office = office().await;
    let mut visitor = office.at(PAYMENTS).await;
    visitor.choose("Payment method", "Cash");
    visitor.fill("Amount", "50");
    visitor.press(OLDEST).await;
    visitor.press(TAKE).await;
    visitor.find(Role::Dialog).says("Cash");
    visitor.press("Close").await;
    assert!(visitor.find("Cash").is_on());
    let address = visitor.address();
    assert!(address.contains("method=CASH"), "{address}");
    assert!(!address.contains("Stubbins"), "{address}");

    choose(&mut visitor, FAKELEY).await;
    assert!(visitor.find("Cash").is_on());
    visitor.fill("Amount", "33");
    visitor.press(OLDEST).await;
    visitor.press(TAKE).await;
    let payment = office.payments().await.pop().unwrap();
    assert_eq!(
        (payment.amount_cents, payment.method),
        (3_300, PaymentMethod::Cash)
    );
}

/// The number belongs to one check, and the next one has another.
#[tokio::test]
async fn after_a_check_the_next_payment_is_one_as_well_and_asks_for_its_number() {
    let mut visitor = office().await.at(PAYMENTS).await;
    visitor.choose("Payment method", "Check");
    visitor.leave("Check").await;
    visitor.fill("Check number", "10442");
    visitor.fill("Amount", "50");
    visitor.press(OLDEST).await;
    visitor.press(TAKE).await;
    visitor.press("Close").await;
    assert!(visitor.find(Role::Radio.named("Check")).is_on());
    assert_eq!(visitor.find("Check number").value(), "");
    assert_eq!(visitor.find("Amount").value(), "");
}

/// Anybody can write an address. A way to pay that the desk does not take is none, and then it is a card as always.
#[tokio::test]
async fn an_address_chooses_only_a_method_that_the_desk_takes() {
    let office = office().await;
    let card = "Card keyed at the desk";
    for (address, method) in [
        ("", card),
        ("?method=CARD", card),
        ("?method=CASH", "Cash"),
        ("?method=CHECK", "Check"),
        ("?method=ACH", card),
        ("?method=made-up", card),
    ] {
        let visitor = office.at(&format!("{PAYMENTS}{address}")).await;
        let radios = visitor.all(Role::Radio);
        let on: Vec<_> = radios.iter().filter(|radio| radio.is_on()).collect();
        assert_eq!(on.len(), 1, "{address}");
        assert_eq!(on[0].name(), method, "{address}");
    }
}

/// Whatever somebody types while an answer is on its way belongs to the visit, and not to the place where its row stood.
#[tokio::test]
async fn every_row_and_its_amount_say_which_visit_they_are_about() {
    let office = office().await;
    let biller = office.demo.signed_in_as("biller");
    let mut visitor = office.at(PAYMENTS).await;
    for (payer, balance) in [("Stubbins, Dummonde $310.00", 31_000), (FAKELEY, 3_300)] {
        choose(&mut visitor, payer).await;
        let lines = path::statement_lines(office.statement(balance).await.id);
        let lines: Value = biller.get(&lines).await.json().unwrap();
        let visits = lines["data"].as_array().unwrap().iter();
        let visits = visits.map(|line| {
            let visit = line["encounterId"].as_str().unwrap();
            [format!("visit-{visit}"), format!("tender-{visit}-amount")]
        });
        let rows = visitor
            .find(Role::Table.named("Open visits"))
            .all(Role::Row);
        // The first one has the names of the columns.
        let rows = rows[1..].iter().map(|row| {
            let amount = row.all(Role::SpinButton).remove(0);
            [row, &amount].map(|one| one.attribute("id").unwrap_or_default().to_owned())
        });
        assert_eq!(
            rows.collect::<BTreeSet<_>>(),
            visits.collect::<BTreeSet<_>>(),
            "{payer}"
        );
    }
}

#[tokio::test]
async fn the_number_of_a_check_is_asked_for_only_when_it_is_one() {
    let office = office().await;
    let mut visitor = office.at(PAYMENTS).await;
    visitor.finds_no("Check number");
    visitor.choose("Payment method", "Check");
    visitor.leave("Check").await;
    visitor.fill("Check number", " 10442 ");
    visitor.fill("Amount", "10");
    visitor.press(OLDEST).await;
    // Whoever changes their mind twice does not type it twice.
    visitor.choose("Payment method", "Cash");
    visitor.leave("Cash").await;
    visitor.finds_no("Check number");
    visitor.choose("Payment method", "Check");
    visitor.leave("Check").await;
    visitor.press(TAKE).await;
    visitor.find(Role::Dialog).says("Check 10442");
    let payment = office.payments().await.pop().unwrap();
    assert_eq!(payment.method, PaymentMethod::Check);
    assert_eq!(payment.reference.as_deref(), Some("10442"));
}

#[tokio::test]
async fn cash_has_no_number_even_if_one_was_typed_before() {
    let office = office().await;
    let mut visitor = office.at(PAYMENTS).await;
    visitor.choose("Payment method", "Check");
    visitor.leave("Check").await;
    visitor.fill("Check number", "10442");
    visitor.choose("Payment method", "Cash");
    visitor.leave("Cash").await;
    visitor.fill("Amount", "10");
    visitor.press(OLDEST).await;
    visitor.press(TAKE).await;
    visitor.find(Role::Dialog).says("Cash");
    let payment = office.payments().await.pop().unwrap();
    assert_eq!(
        (payment.method, payment.reference),
        (PaymentMethod::Cash, None)
    );
}

#[tokio::test]
async fn no_visit_takes_more_than_is_open_on_it() {
    let office = office().await;
    let before = office.payments().await.len();
    let mut visitor = office.at(PAYMENTS).await;
    visitor.fill("Amount", "215");
    visitor.fill(FIRST, "215");
    visitor.leave(FIRST).await;
    let says = "Only $214.00 is outstanding on this visit.";
    visitor.sees(says);
    visitor.press(TAKE).await;
    assert_eq!(visitor.status(), 422);
    assert_eq!(visitor.find(FIRST).mistake().as_deref(), Some(says));
    assert_eq!(visitor.find("Amount").value(), "215");
    assert_eq!(office.payments().await.len(), before);
}

#[tokio::test]
async fn an_amount_that_cannot_be_read_counts_as_nothing_and_says_so() {
    let mut visitor = office().await.at(PAYMENTS).await;
    visitor.fill("Amount", "38.005");
    visitor.leave("Amount").await;
    assert!(visitor.find(TAKE).is_disabled());
    let says = "Enter the amount that is being paid, such as 38.00.";
    assert_eq!(visitor.find("Amount").mistake().as_deref(), Some(says));
    visitor.fill("Amount", "38");
    visitor.fill(FIRST, "1e1");
    visitor.leave(FIRST).await;
    let says = "Enter an amount such as 38.00, or leave this empty.";
    assert_eq!(visitor.find(FIRST).mistake().as_deref(), Some(says));
    visitor.sees("$38.00");
    assert!(visitor.find(TAKE).is_disabled());
}

#[tokio::test]
async fn what_somebody_else_was_paid_in_the_meantime_is_not_paid_twice() {
    let office = office().await;
    let mut first = office.at(PAYMENTS).await;
    let mut second = office.at(PAYMENTS).await;
    for visitor in [&mut first, &mut second] {
        visitor.fill("Amount", "50");
        visitor.press(OLDEST).await;
    }
    let before = office.payments().await.len();
    first.press(TAKE).await;
    second.press(TAKE).await;
    assert_eq!(second.status(), 422);
    second.sees("What Dummonde Stubbins owes has changed since this page was opened.");
    assert_eq!(office.payments().await.len(), before + 1);
    // The amounts are still there, beside what is open now, and it can go on from here.
    assert_eq!(allocated(&second), ["50", "0"]);
    second.sees("Balance $260.00");
    second.press(TAKE).await;
    second.find(Role::Dialog).says("50.00 US dollars");
    assert_eq!(office.payments().await.len(), before + 2);
    assert_eq!(office.statement(21_000).await.balance_cents, 21_000);
}

/// Both have pressed before one of the two payments is there, so neither page can know of the other one.
#[tokio::test]
async fn two_people_who_press_at_the_same_moment_do_not_take_the_same_money_twice() {
    let office = office().await;
    let mut first = office.at(PAYMENTS).await;
    let mut second = office.at(PAYMENTS).await;
    for visitor in [&mut first, &mut second] {
        visitor.fill("Amount", "214");
        visitor.press(OLDEST).await;
    }
    let before = office.payments().await.len();
    // While somebody else changes something on the statement, both payments wait for it.
    let practice = office.demo.open().await.unwrap();
    let this = Filter::default().is("id", office.statement(31_000).await.id);
    let on_paper = json!({ "deliveredVia": "PRINT" });
    practice
        .update::<Statement>(&this, &on_paper)
        .await
        .unwrap();
    tokio::join!(first.press(TAKE), second.press(TAKE), async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        practice.commit().await.unwrap();
    });
    assert_eq!(office.payments().await.len(), before + 1);
    let mut both = [first, second];
    both.sort_by_key(|visitor| visitor.status());
    let [taken, refused] = both;
    taken.find(Role::Dialog).says("214.00 US dollars");
    assert_eq!(refused.status(), 422);
    refused.sees("What Dummonde Stubbins owes has changed since this page was opened.");
    // The first visit is paid, so what was typed for it does not stand beside the other one.
    refused.sees("Balance $96.00");
    assert_eq!(refused.find(SECOND).value(), "0");
    refused.finds_no(FIRST);
}

#[tokio::test]
async fn as_much_for_other_visits_is_shown_before_it_is_paid() {
    let office = office().await;
    let mut visitor = office.at(PAYMENTS).await;
    visitor.fill("Amount", "50");
    visitor.press(OLDEST).await;
    // One visit costs less by now, and the other one as much more.
    let lines = office.lines(&office.statement(31_000).await).await;
    for (line, cents) in lines.iter().zip([20_400, 10_600]) {
        let charge = line.open[0].charge_item_id.unwrap();
        let price = json!({ "totalPriceCents": cents });
        office.changes::<ChargeItem>(charge, &price).await;
    }
    let before = office.payments().await.len();
    visitor.press(TAKE).await;
    assert_eq!(visitor.status(), 422);
    visitor.sees("What Dummonde Stubbins owes has changed since this page was opened.");
    assert_eq!(office.payments().await.len(), before);
    visitor.sees("Deep cleaning of a wound 204.00 US dollars");
    visitor.sees("Heart tracing with report 106.00 US dollars");
    visitor.press(TAKE).await;
    visitor.find(Role::Dialog).says("50.00 US dollars");
}

/// The page looks over the form whenever somebody leaves a field. It must not take what has changed for granted then.
#[tokio::test]
async fn whoever_goes_on_typing_is_told_that_somebody_else_was_paid() {
    let office = office().await;
    let mut first = office.at(PAYMENTS).await;
    let mut second = office.at(PAYMENTS).await;
    first.fill("Amount", "50");
    first.press(OLDEST).await;
    first.press(TAKE).await;
    second.fill("Amount", "50");
    second.leave("Amount").await;
    second.press(OLDEST).await;
    let before = office.payments().await.len();
    second.press(TAKE).await;
    assert_eq!(second.status(), 422);
    second.sees("What Dummonde Stubbins owes has changed since this page was opened.");
    assert_eq!(office.payments().await.len(), before);
}

#[tokio::test]
async fn a_balance_that_was_brought_along_moves_by_what_was_paid_and_no_more() {
    let office = office().await;
    // It says 40 dollars more than its visits come to.
    let statement = office.statement(3_300).await;
    let more = json!({ "balanceCents": 7_300 });
    let patched = office
        .demo
        .signed_in_as("biller")
        .patch(&path::statement(statement.id), &more)
        .await;
    assert_eq!(patched.status, 200);
    let mut visitor = office.at(PAYMENTS).await;
    choose(&mut visitor, "Fakeley, Syntheta $73.00").await;
    visitor.fill("Amount", "33");
    visitor.press(OLDEST).await;
    visitor.press(TAKE).await;
    visitor.find(Role::Dialog).says("33.00 US dollars");
    assert_eq!(office.now(statement.id).await.balance_cents, 4_000);
}

/// Neither can happen without the other, so no statement asks for what was paid.
#[tokio::test]
async fn a_payment_and_its_statement_are_one_request() {
    let office = office().await;
    let statement = office.statement(3_300).await;
    let mut visitor = office.at(PAYMENTS).await;
    choose(&mut visitor, FAKELEY).await;
    visitor.fill("Amount", "33");
    visitor.press(OLDEST).await;
    visitor.press(TAKE).await;
    assert_eq!(office.now(statement.id).await.balance_cents, 0);
    let asked = office.api.asked().into_iter();
    let changes: Vec<_> = asked.filter(|asked| asked.method != "GET").collect();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].address, path::PAYMENTS);
}

#[tokio::test]
async fn whoever_presses_twice_takes_one_payment() {
    let office = office().await;
    let before = office.payments().await.len();
    let mut visitor = office.at(PAYMENTS).await;
    visitor.fill("Amount", "50");
    visitor.press(OLDEST).await;
    visitor.press_twice(TAKE).await;
    // The second answer is the one that they see, and it leads to the payment that the first one took.
    let payments = office.payments().await;
    assert_eq!(payments.len(), before + 1);
    assert!(visitor.address().contains(&payments[before].id.to_string()));
    visitor.find(Role::Dialog).says("50.00 US dollars");
    assert_eq!(office.statement(26_000).await.balance_cents, 26_000);
}

/// Records what the button on this page would record, as if its answer had never arrived.
async fn taken_without_an_answer(office: &Office, visitor: &Visitor, cents: i32) {
    let take = visitor.find(TAKE).attribute("value").unwrap().to_owned();
    let statement = office.statement(31_000).await;
    let payment = json!({
        "id": take, "patientId": statement.patient_id, "source": "PATIENT", "method": "CARD",
        "status": "POSTED", "amountCents": cents, "settles": true,
    });
    let biller = office.demo.signed_in_as("biller");
    assert_eq!(biller.post(path::PAYMENTS, &payment).await.status, 201);
}

#[tokio::test]
async fn whoever_presses_once_more_because_no_answer_came_finds_the_payment() {
    let office = office().await;
    let before = office.payments().await.len();
    let mut visitor = office.at(PAYMENTS).await;
    visitor.fill("Amount", "50");
    visitor.press(OLDEST).await;
    let take = visitor.find(TAKE).attribute("value").map(str::to_owned);
    office.api.is_silent("POST", path::PAYMENTS);
    visitor.press(TAKE).await;
    visitor.sees("It is not certain whether this was saved.");
    assert_eq!(
        visitor.find(TAKE).attribute("value").map(str::to_owned),
        take
    );
    taken_without_an_answer(&office, &visitor, 5_000).await;
    visitor.press(TAKE).await;
    visitor.find(Role::Dialog).says("50.00 US dollars");
    assert_eq!(office.payments().await.len(), before + 1);
}

/// Somebody has gone back to a page whose payment was taken, and types another amount.
#[tokio::test]
async fn another_amount_is_not_taken_for_the_payment_that_is_there() {
    let office = office().await;
    let before = office.payments().await.len();
    let mut visitor = office.at(PAYMENTS).await;
    visitor.fill("Amount", "60");
    visitor.press(OLDEST).await;
    taken_without_an_answer(&office, &visitor, 5_000).await;
    visitor.press(TAKE).await;
    assert_eq!(visitor.status(), 422);
    visitor.does_not_see("taken");
    assert_eq!(visitor.find("Amount").value(), "60");
    assert_eq!(office.payments().await.len(), before + 1);
}

#[tokio::test]
async fn enter_in_a_field_takes_no_payment() {
    let office = office().await;
    let before = office.payments().await.len();
    let mut visitor = office.at(PAYMENTS).await;
    visitor.fill("Amount", "50");
    visitor.press(OLDEST).await;
    visitor.press_enter("Amount").await;
    assert_eq!(visitor.status(), 200);
    assert_eq!(visitor.find("Amount").value(), "50");
    assert!(!visitor.find(TAKE).is_disabled());
    assert_eq!(office.payments().await.len(), before);
}

/// Nothing sends the form by itself then, so a button does.
#[tokio::test]
async fn a_payment_is_divided_by_hand_without_the_program() {
    let office = office().await;
    let mut visitor = office.at(PAYMENTS).await;
    let show = |region| Role::Button.named("Show").within(Role::Region, region);
    visitor.choose("Patient", FAKELEY);
    visitor.press(show("Who is paying")).await;
    visitor.sees("Balance $33.00");
    let field = "Amount allocated to the visit on 12 Jun 2026";
    visitor.choose("Payment method", "Check");
    visitor.fill("Amount", "20");
    visitor.fill(field, "20");
    visitor.press(show("Which visits this pays")).await;
    visitor.sees("Fully allocated");
    visitor.fill("Check number", "10442");
    visitor.press(TAKE).await;
    visitor.find(Role::Dialog).says("Check 10442");
    assert_eq!(office.statement(1_300).await.balance_cents, 1_300);
}

#[tokio::test]
async fn nobody_is_told_that_a_payment_was_taken_when_no_answer_came() {
    let office = office().await;
    let mut visitor = office.at(PAYMENTS).await;
    visitor.fill("Amount", "50");
    visitor.press(OLDEST).await;
    office.api.is_silent("POST", path::PAYMENTS);
    visitor.press(TAKE).await;
    assert_eq!(visitor.status(), 422);
    visitor.does_not_see("taken");
    visitor.sees("It is not certain whether this was saved.");
    assert_eq!(visitor.find("Amount").value(), "50");
    assert_eq!(allocated(&visitor), ["50", "0"]);
}

#[tokio::test]
async fn whoever_may_only_look_is_told_so_and_nothing_is_recorded() {
    let office = office().await;
    let before = office.payments().await.len();
    let mut visitor = office.server.signed_in("front-desk");
    visitor.open(PAYMENTS).await;
    visitor.fill("Amount", "50");
    visitor.press(OLDEST).await;
    visitor.press(TAKE).await;
    assert_eq!(visitor.status(), 422);
    visitor.sees("Your role does not include access to this screen.");
    assert_eq!(visitor.find("Amount").value(), "50");
    assert_eq!(office.payments().await.len(), before);
}

#[tokio::test]
async fn the_empty_desk_says_that_there_is_nothing_to_collect() {
    let (_, _, mut visitor) = stand_in().await;
    visitor.open(PAYMENTS).await;
    visitor.sees("No balances to collect");
    visitor.finds_no(TAKE);
    visitor.sees("No payments yet");
    visitor.sees("Nothing has been taken today.");
    let schedule = visitor.find(Role::Link.named("Go to the schedule"));
    assert_eq!(schedule.attribute("href"), Some("/schedule"));
}

#[tokio::test]
async fn accounts_that_did_not_come_can_be_asked_for_again() {
    let office = office().await;
    office.api.is_silent("GET", path::WORKLIST);
    let visitor = office.at(PAYMENTS).await;
    assert_eq!(visitor.status(), 200);
    visitor.finds_no(TAKE);
    visitor.find(Role::Link.named("Try again"));
    // What was taken is another question, and has its answer.
    visitor.sees("RCP-70412");
}

#[tokio::test]
async fn what_was_typed_survives_an_api_that_is_away_for_a_moment() {
    let office = office().await;
    let mut visitor = office.at(PAYMENTS).await;
    let there = office.demo.signed_in_as("biller").get(path::WORKLIST).await;
    let there: serde_json::Value = serde_json::from_str(&there.text()).unwrap();
    visitor.fill("Amount", "50");
    office.api.is_silent("GET", path::WORKLIST);
    visitor.press(OLDEST).await;
    visitor.finds_no("Amount");
    office.api.answers("GET", path::WORKLIST, &there);
    visitor.press("Try again").await;
    assert_eq!(visitor.find("Amount").value(), "50");
    assert_eq!(
        visitor.find("Patient").chosen(),
        "Stubbins, Dummonde $310.00"
    );
}

#[tokio::test]
async fn the_palette_leads_to_the_amount_the_allocation_and_the_newest_receipt() {
    let mut visitor = office().await.at(PAYMENTS).await;
    visitor.fill("Amount", "40");
    visitor
        .press("Allocate this payment oldest visit first")
        .await;
    assert_eq!(allocated(&visitor), ["40", "0"]);
    visitor.press("Open the last receipt").await;
    visitor.find(Role::Dialog.named("Receipt RCP-70412"));
}

#[tokio::test]
async fn whoever_looks_at_a_receipt_does_not_turn_to_somebody_else() {
    let mut visitor = office().await.at(PAYMENTS).await;
    choose(&mut visitor, FAKELEY).await;
    let links = visitor.all(Role::Link);
    let receipt = links.iter().find(|link| link.name().contains("RCP-70412"));
    let receipt = receipt.unwrap().name();
    visitor.press(receipt.as_str()).await;
    visitor.find(Role::Dialog).says("Tess Patientsson");
    visitor.press("Refund payment").await;
    visitor.press("Refund payment").await;
    visitor.press("Keep payment").await;
    visitor.press(Role::Link.named("Close")).await;
    assert_eq!(visitor.find("Patient").chosen(), FAKELEY);
}

#[tokio::test]
async fn an_older_receipt_opens_over_what_is_typed_and_closes_without_losing_it() {
    let office = office().await;
    let mut visitor = office.at(PAYMENTS).await;
    visitor.choose("Payment method", "Check");
    visitor.fill("Amount", "50");
    visitor.press(OLDEST).await;
    visitor.fill("Check number", "10442");
    let buttons = visitor.all(Role::Button);
    let receipt = buttons
        .iter()
        .find(|button| button.name().contains("RCP-70412"));
    let receipt = receipt.unwrap().name();
    visitor.press(receipt.as_str()).await;
    let there = visitor.find(Role::Dialog.named("Receipt RCP-70412"));
    there.says("Tess Patientsson");
    // Whoever takes that one back comes to the account they were at.
    let void = visitor.find("Void payment");
    let payer = format!("account={}", office.statement(31_000).await.patient_id);
    assert!(void.attribute("href").unwrap().contains(&payer));
    visitor.press("Close").await;
    visitor.finds_no(Role::Dialog);
    assert_eq!(visitor.find("Amount").value(), "50");
    assert_eq!(visitor.find("Check number").value(), "10442");
    visitor.sees("Fully allocated");
    assert!(!visitor.find(TAKE).is_disabled());
    // The palette opens the last one the same way.
    visitor
        .press(Role::Option.named("Open the last receipt"))
        .await;
    visitor.press("Close").await;
    assert_eq!(visitor.find("Amount").value(), "50");
}

/// To choose how somebody pays is something to lose as well. An address can say it, so the way to a receipt is one.
#[tokio::test]
async fn an_older_receipt_opens_over_the_method_that_was_chosen() {
    let mut visitor = office().await.at(PAYMENTS).await;
    visitor.choose("Payment method", "Cash");
    visitor.leave("Cash").await;
    let links = visitor.all(Role::Link).into_iter();
    let mut names = links.map(|link| link.name());
    let receipt = names.find(|name| name.contains("RCP-70412")).unwrap();
    visitor.press(receipt.as_str()).await;
    visitor.press(Role::Link.named("Close")).await;
    assert!(visitor.find("Cash").is_on());
    visitor.press("Open the last receipt").await;
    visitor.press(Role::Link.named("Close")).await;
    assert!(visitor.find("Cash").is_on());
}

/// Another service comes in late on the visit of a statement, for the day before. The one that the statement asked for costs 5
/// dollars more by now. Whoever pays what the statement says has settled it. The rest goes to what came in since. None of the
/// services gets more than is open on it, and the receipt has each of them once.
#[tokio::test]
async fn the_charges_of_a_visit_are_paid_one_after_the_other() {
    const EAR: &str = "Ear wax removal";
    const BOTH: &str = "Ear wax removal, Giving a vaccine";
    for (dollars, day, services, parts) in [
        ("33", 12, EAR, [Some(3_300), None]),
        ("40", 11, BOTH, [Some(3_300), Some(700)]),
        ("48", 11, BOTH, [Some(3_800), Some(1_000)]),
    ] {
        let office = office().await;
        let statement = office.statement(3_300).await;
        let [told, late] = office.charges_more_since(&statement).await;

        let mut visitor = office.at(PAYMENTS).await;
        choose(&mut visitor, FAKELEY).await;
        visitor.sees("Ear wax removal $15.00 is not on the statement 48.00 US dollars");
        visitor.fill("Amount", dollars);
        visitor.press(OLDEST).await;
        visitor.press(TAKE).await;
        let receipt = format!("Applied {day} Jun 2026 {services} {dollars}.00 US dollars Void");
        visitor.find(Role::Dialog).says(&receipt);
        assert_eq!(office.now(statement.id).await.balance_cents, 0);

        let payment = office.payments().await.pop().unwrap();
        let of_it = Filter::default().is("paymentId", payment.id);
        let applied = office.demo.rows::<PaymentAllocation>(&of_it).await;
        let applied = applied.unwrap();
        let to = |charge| {
            let mut to_it = applied
                .iter()
                .filter(|part| part.charge_item_id == Some(charge));
            let cents = to_it.next().map(|part| part.amount_cents);
            assert!(to_it.next().is_none(), "{applied:?}");
            cents
        };
        assert_eq!([to(told), to(late)], parts, "{dollars}");
    }
}

/// A statement asks for two visits, and the older one costs more by now. Whoever pays what the statement says has settled it,
/// because that is paid on both visits before the rest of the first one.
#[tokio::test]
async fn what_a_statement_asks_for_is_paid_on_every_visit_before_the_rest() {
    for (dollars, parts, left) in [
        ("170", ["170", "0"], 14_000),
        ("310", ["214", "96"], 0),
        ("320", ["224", "96"], 0),
    ] {
        let office = office().await;
        let statement = office.statement(31_000).await;
        office.charges_more_since(&statement).await;
        let mut visitor = office.at(PAYMENTS).await;
        visitor.fill("Amount", dollars);
        visitor.press(OLDEST).await;
        let first = visitor.find("Amount allocated to the visit on 13 Apr 2026");
        assert_eq!([first.value(), visitor.find(SECOND).value()], parts);
        visitor.press(TAKE).await;
        visitor
            .find(Role::Dialog)
            .says(&format!("{dollars}.00 US dollars"));
        assert_eq!(office.now(statement.id).await.balance_cents, left);
    }
}

/// A service that a statement asks for goes out on a claim. The insurer has still to decide, and whoever wants to pay what the
/// statement says can. The receipt names that service, and not what came in since.
#[tokio::test]
async fn what_waits_for_an_insurer_can_be_paid_when_a_statement_asks_for_it() {
    let office = office().await;
    let statement = office.statement(3_300).await;
    let [told, _] = office.charges_more_since(&statement).await;
    let claim = office.claims(&[told]).await;
    let mut visitor = office.at(PAYMENTS).await;
    choose(&mut visitor, FAKELEY).await;
    visitor.sees("$10.00 is not on the statement 43.00 US dollars");
    visitor.fill("Amount", "33");
    visitor.press(OLDEST).await;
    visitor.press(TAKE).await;
    let receipt = "Applied 12 Jun 2026 Ear wax removal 33.00 US dollars Void";
    visitor.find(Role::Dialog).says(receipt);
    assert_eq!(office.now(statement.id).await.balance_cents, 0);
    let of_it = Filter::default().is("claimId", claim);
    let applied = office.demo.rows::<PaymentAllocation>(&of_it).await;
    assert_eq!(applied.unwrap().len(), 1);
}

/// A statement lets somebody off a part of the older visit, and another one is about the newer visit. Whoever pays what the two
/// say has settled both. The part that nobody asks for is paid last.
#[tokio::test]
async fn what_somebody_was_let_off_is_not_taken_from_another_statement() {
    let office = office().await;
    let first = office.statement(31_000).await;
    let biller = office.demo.signed_in_as("biller");
    let less = json!({ "balanceCents": 20_000, "periodEnd": "2026-04-14" });
    let answer = biller.patch(&path::statement(first.id), &less).await;
    assert_eq!(answer.status, 200, "{answer}");
    let newer = json!({
        "patientId": first.patient_id, "balanceCents": 9_600, "status": "SENT",
        "periodStart": "2026-04-28", "periodEnd": "2026-04-28",
    });
    let answer = biller.post(path::STATEMENTS, &newer).await;
    assert_eq!(answer.status, 201, "{answer}");

    let mut visitor = office.at(PAYMENTS).await;
    visitor.sees("$14.00 is not on the statement");
    for (amount, divided) in [("310", ["214", "96"]), ("296", ["200", "96"])] {
        visitor.fill("Amount", amount);
        visitor.press(OLDEST).await;
        assert_eq!(allocated(&visitor), divided);
    }
    visitor.press(TAKE).await;
    visitor.find(Role::Dialog).says("296.00 US dollars");
    let theirs = office.statements().await.into_iter();
    let theirs = theirs.filter(|statement| statement.patient_id == first.patient_id);
    let says: Vec<_> = theirs.map(|statement| statement.balance_cents).collect();
    assert_eq!(says, [0, 0]);
}

/// Sends another statement about the same visits as this one. The first of them can begin a day earlier.
async fn another(office: &Office, statement: &Statement, balance: i32) -> Statement {
    let begins = statement.period_start.unwrap().yesterday().unwrap();
    let another = json!({
        "patientId": statement.patient_id, "balanceCents": balance, "status": "SENT",
        "periodStart": begins.to_string(), "periodEnd": statement.period_end,
    });
    let biller = office.demo.signed_in_as("biller");
    let answer = biller.post(path::STATEMENTS, &another).await;
    assert_eq!(answer.status, 201, "{answer}");
    let another: Value = answer.json().unwrap();
    let id = another["id"].as_str().unwrap().parse().unwrap();
    office.now(id).await
}

/// A statement asks for one service, and a newer one also for what has come in since. Then more comes in, for the day before.
/// Whoever pays what the newer statement says has settled both of them.
#[tokio::test]
async fn whoever_pays_the_newer_of_two_statements_has_settled_both() {
    let office = office().await;
    let first = office.statement(3_300).await;
    office.charges_more_since(&first).await;
    let newer = another(&office, &first, 4_800).await;
    office.charges_more_since(&newer).await;
    let mut visitor = office.at(PAYMENTS).await;
    choose(&mut visitor, "Fakeley, Syntheta $81.00").await;
    visitor.sees("$15.00 is not on the statement");
    visitor.fill("Amount", "48");
    visitor.press(OLDEST).await;
    visitor.press(TAKE).await;
    visitor.find(Role::Dialog).says("48.00 US dollars");
    for statement in [first, newer] {
        assert_eq!(office.now(statement.id).await.balance_cents, 0);
    }
}

/// Two statements are about the same visits, and the first visit has got dearer since. Neither asks for that until somebody says
/// a new balance for one of them. Then it counts as asked for, whichever of the two says so.
#[tokio::test]
async fn of_two_statements_about_a_visit_the_one_that_asks_for_more_counts() {
    for which in 0..2 {
        let office = office().await;
        let statement = office.statement(31_000).await;
        let another = another(&office, &statement, 31_000).await;
        let biller = office.demo.signed_in_as("biller");
        office.charges_more_since(&statement).await;

        let divided = async |visitor: &mut Visitor| {
            visitor.fill("Amount", "315");
            visitor.press(OLDEST).await;
            let first = visitor.find("Amount allocated to the visit on 13 Apr 2026");
            [first.value(), visitor.find(SECOND).value()]
        };
        let mut visitor = office.at(PAYMENTS).await;
        visitor.sees("$15.00 is not on the statement");
        assert_eq!(divided(&mut visitor).await, ["219", "96"]);

        let more = path::statement([statement.id, another.id][which]);
        let answer = biller
            .patch(&more, &json!({ "balanceCents": 32_500 }))
            .await;
        assert_eq!(answer.status, 200, "{answer}");
        let mut visitor = office.at(PAYMENTS).await;
        visitor.does_not_see("is not on the statement");
        assert_eq!(divided(&mut visitor).await, ["229", "86"]);
    }
}

/// An insurer has still to decide about a service when a second statement goes out, so that asks only for what has come in since.
/// Then the insurer decides, and together the two statements ask for all that is open on that visit. It is paid before what
/// neither of them asks for, which is on an older visit.
#[tokio::test]
async fn two_statements_can_ask_for_different_services_of_one_visit() {
    let office = office().await;
    let first = office.statement(31_000).await;
    office.charges_more_since(&first).await;
    let biller = office.demo.signed_in_as("biller");
    let lines = biller.get(&path::statement_lines(first.id)).await;
    let lines: Value = lines.json().unwrap();
    let there = &lines["data"][1]["open"][0]["chargeItemId"];
    let there = there.as_str().unwrap().parse().unwrap();
    let claim = office.claims(&[there]).await;
    office.gives_a_vaccine_too(there, 1_200).await;
    let only_the_second = json!({
        "patientId": first.patient_id, "balanceCents": 1_200, "status": "SENT",
        "periodStart": "2026-04-27", "periodEnd": "2026-04-28",
    });
    let second = biller.post(path::STATEMENTS, &only_the_second).await;
    assert_eq!(second.status, 201, "{second}");
    let second: Value = second.json().unwrap();
    let second = second["id"].as_str().unwrap().parse().unwrap();
    office.decides(claim, 9_600).await;

    let mut visitor = office.at(PAYMENTS).await;
    visitor.sees("$15.00 is not on the statement 229.00 US dollars");
    visitor.does_not_see("$12.00 is not on the statement");
    visitor.fill("Amount", "322");
    visitor.press(OLDEST).await;
    let parts = ["13 Apr 2026", "27 Apr 2026"].map(|day| {
        let part = format!("Amount allocated to the visit on {day}");
        visitor.find(part.as_str()).value()
    });
    assert_eq!(parts, ["214", "108"]);
    visitor.press(TAKE).await;
    visitor.find(Role::Dialog).says("322.00 US dollars");
    for statement in [first.id, second] {
        assert_eq!(office.now(statement).await.balance_cents, 0);
    }
}

/// Two statements about the same visits. They ask for 200 of the 214 dollars that are open on the first visit. The API says how
/// many dollars are open on the second one, for which charges, and how many cents of that each statement asks for. The page
/// says how much nobody has asked for yet. That is paid last, and no visit gets more than is open on it. When all of it is paid,
/// this says what each charge of the second visit gets.
async fn paid_for_each<const N: usize>(
    [open, new]: [i64; 2],
    asked: [(i64, [(&str, i64); N]); 2],
) -> Vec<(String, i64)> {
    let office = office().await;
    let first = office.statement(31_000).await;
    let lines = office.demo.signed_in_as("biller");
    let lines = lines.get(&path::statement_lines(first.id)).await;
    let mut lines: Value = lines.json().unwrap();
    let another = another(&office, &first, 31_000).await;
    lines["data"][0]["askedForCents"] = json!(20_000);
    for (statement, (asked_for, open_for)) in [first.id, another.id].into_iter().zip(asked) {
        let open_for = open_for.map(|(charge, cents)| {
            json!({
                "claimId": null, "chargeItemId": charge, "awaitsInsurer": false,
                "outstandingCents": cents,
            })
        });
        let line = &mut lines["data"][1];
        line["outstandingCents"] = json!(open * 100);
        line["askedForCents"] = json!(asked_for);
        line["open"] = json!(open_for.as_slice());
        let path = path::statement_lines(statement);
        office.api.answers("GET", &path, &lines);
    }
    let mut visitor = office.at(PAYMENTS).await;
    let words = "is not on the statement";
    let new_on_each = [14, new].into_iter().filter(|new| *new > 0);
    let new_on_each: Vec<_> = new_on_each.collect();
    assert_eq!(visitor.text().matches(words).count(), new_on_each.len());
    for new in new_on_each {
        visitor.sees(&format!("${new}.00 {words}"));
    }

    let asked_for = open - new;
    for (amount, expected) in [
        (1_000, [214, open]),
        (207 + asked_for, [207, asked_for]),
        (214 + open, [214, open]),
    ] {
        visitor.fill("Amount", &amount.to_string());
        visitor.press(OLDEST).await;
        assert_eq!(
            allocated(&visitor),
            expected.map(|dollars| dollars.to_string())
        );
    }

    visitor.press(TAKE).await;
    let sent = office.api.took("POST", path::PAYMENTS).json();
    let applied = sent["allocations"].as_array().unwrap().iter();
    let applied = applied.map(|part| {
        let charge = part["chargeItemId"].as_str().unwrap();
        (charge.to_owned(), part["amountCents"].as_i64().unwrap())
    });
    let mut applied: Vec<_> = applied.collect();
    let all: i64 = applied.iter().map(|(_, cents)| cents).sum();
    assert_eq!(
        (all, &sent["amountCents"]),
        ((214 + open) * 100, &json!(all))
    );
    let (_, on_first) = applied.remove(0);
    assert_eq!(on_first, 21_400);
    applied
}

const ONE: &str = "019f7285-0000-7000-8000-000000000001";
const OTHER: &str = "019f7285-0000-7000-8000-000000000002";

/// Somebody has paid 5 dollars too much for one service of a visit, and that is there for the others. Two statements ask for a
/// different one each. Together they do not ask for more than there is.
#[tokio::test]
async fn nobody_is_asked_for_more_than_is_open_on_a_visit() {
    let first = (1_000, [(ONE, 1_000), (OTHER, 500)]);
    let second = (1_000, [(OTHER, 1_000), (ONE, 500)]);
    let paid = paid_for_each([15, 0], [first, second]).await;
    assert_eq!(paid, [(ONE.to_owned(), 1_000), (OTHER.to_owned(), 500)]);
}

/// One service costs more than what the first statement asks for. The second one asks for more of it, and nobody has asked for the
/// rest or for the other service yet. Whoever pays all of it pays for both, and nothing twice.
#[tokio::test]
async fn no_service_gets_more_than_is_open_on_it() {
    let open = [(ONE, 1_700), (OTHER, 500), (ONE, 300)];
    let (first, second) = ((1_000, open), (1_500, open));
    for both in [[first, second], [second, first]] {
        let paid = paid_for_each([25, 10], both).await;
        assert_eq!(paid, [(ONE.to_owned(), 2_000), (OTHER.to_owned(), 500)]);
    }
}

/// They have paid too much for a third service, and each statement takes that off what it asks for itself. So the two can name
/// different services as the one that is still open. What either of them asks for is asked for.
#[tokio::test]
async fn two_statements_can_name_different_services_as_open() {
    let (first, second) = ((0, [(OTHER, 500)]), (500, [(ONE, 500)]));
    for both in [[first, second], [second, first]] {
        let paid = paid_for_each([5, 0], both).await;
        assert_eq!(paid, [(ONE.to_owned(), 500)]);
    }
}

/// An insurer still has to decide about a service. The newer of two statements asks for the copay of it ahead, and the older one
/// does not. Whoever pays what the newer one says owes nothing on either, and has paid nothing too much on the older one.
#[tokio::test]
async fn a_copay_is_open_when_one_of_two_statements_asks_for_it() {
    let office = office().await;
    let first = office.statement(3_300).await;
    let [_, vaccine] = office.charges_more_since(&first).await;
    let claim = office.claims(&[vaccine]).await;
    let plan = office.row::<Claim>(claim).await.coverage_id;
    let copay = json!({ "copayCents": 400 });
    office.changes::<Coverage>(plan, &copay).await;
    let newer = another(&office, &first, 4_200).await;

    let mut visitor = office.at(PAYMENTS).await;
    choose(&mut visitor, "Fakeley, Syntheta $75.00").await;
    visitor.does_not_see("is not on the statement");
    visitor.fill("Amount", "42");
    visitor.press(OLDEST).await;
    visitor.press(TAKE).await;
    visitor.find(Role::Dialog).says("42.00 US dollars");
    for statement in [first, newer] {
        assert_eq!(office.now(statement.id).await.balance_cents, 0);
    }
}

/// Two statements ask for something ahead of claims that wait for an insurer. Of the same claim the larger amount is open and not
/// both, and of another one what the only statement asks for that names it. What a statement was let off is open as well, and is
/// paid last.
#[tokio::test]
async fn what_two_statements_ask_for_ahead_is_open_once() {
    let one = (0, vec![(ONE, 400)]);
    let other = |let_off| (let_off, vec![(ONE, 300), (OTHER, 500)]);
    let (other, less) = (other(0), other(600));
    for ahead in [[&one, &other], [&other, &one], [&one, &less], [&less, &one]] {
        let office = office().await;
        let first = office.statement(31_000).await;
        let biller = office.demo.signed_in_as("biller");
        let lines = biller.get(&path::statement_lines(first.id)).await;
        let lines: Value = lines.json().unwrap();
        let another = another(&office, &first, 31_000).await;
        for (statement, (let_off, ahead)) in [first.id, another.id].into_iter().zip(ahead) {
            let mut lines = lines.clone();
            let line = &mut lines["data"][1];
            let mut open = line["outstandingCents"].as_i64().unwrap();
            for (claim, cents) in ahead {
                open += cents;
                line["open"].as_array_mut().unwrap().push(json!({
                    "claimId": claim, "chargeItemId": null, "awaitsInsurer": true,
                    "outstandingCents": cents,
                }));
            }
            line["outstandingCents"] = json!(open);
            line["askedForCents"] = json!(open - let_off);
            let path = path::statement_lines(statement);
            office.api.answers("GET", &path, &lines);
        }

        let mut visitor = office.at(PAYMENTS).await;
        let is_let_off = ahead.contains(&&less);
        let says = visitor.text().contains("$5.00 is not on the statement");
        assert_eq!(says, is_let_off);
        visitor.fill("Amount", "319");
        visitor.press(OLDEST).await;
        assert_eq!(allocated(&visitor), ["214", "105"]);
        visitor.press(TAKE).await;
        let sent = office.api.took("POST", path::PAYMENTS).json();
        let applied = sent["allocations"].as_array().unwrap().iter();
        let to_claims = applied.filter(|part| part["claimId"].is_string());
        let mut to_claims: Vec<_> = to_claims
            .map(|part| (part["claimId"].clone(), part["amountCents"].clone()))
            .collect();
        to_claims.sort_by_key(|(claim, _)| claim.to_string());
        let expected = [(json!(ONE), json!(400)), (json!(OTHER), json!(500))];
        assert_eq!(to_claims, expected);
    }
}

/// Somebody whose statement comes to nothing owes nothing.
#[tokio::test]
async fn nobody_is_asked_for_nothing() {
    let office = office().await;
    let there = office.demo.signed_in_as("biller").get(path::WORKLIST).await;
    let mut there: Value = serde_json::from_str(&there.text()).unwrap();
    for paid in ["Fakeley", "Everybody"] {
        for entry in there["items"].as_array_mut().unwrap() {
            if paid == "Everybody" || entry["balanceCents"] == 3_300 {
                entry["balanceCents"] = json!(0);
            }
        }
        office.api.answers("GET", path::WORKLIST, &there);
        let visitor = office.at(PAYMENTS).await;
        if paid == "Everybody" {
            visitor.sees("No balances to collect");
        } else {
            assert_eq!(visitor.find("Patient").all(Role::Option).len(), 8);
        }
    }
}
