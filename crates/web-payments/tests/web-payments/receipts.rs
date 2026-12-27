//! A receipt, taking a payment back, and what was taken today.

use openrunic_api_payments::path;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::financial::{PaymentAllocation, PaymentStatus};
use serde_json::json;

use crate::support::{NOBODY, Office, markup, office, page, print_button, stand_in};

const PAYMENTS: &str = "/billing/payments";

/// Somebody who has opened the receipt with this number from the list.
async fn reading(office: &Office, number: &str) -> Visitor {
    let mut visitor = office.at(PAYMENTS).await;
    let receipts = visitor.all(Role::Link);
    let link = receipts.iter().find(|link| link.name().contains(number));
    let address = link
        .and_then(|link| link.attribute("href"))
        .unwrap()
        .to_owned();
    visitor.open(&address).await;
    visitor
}

#[tokio::test]
async fn a_past_receipt_opens_from_the_list() {
    let office = office().await;
    let mut visitor = reading(&office, "RCP-70412").await;
    let receipt = visitor.find(Role::Dialog.named("Receipt RCP-70412"));
    for says in [
        "Tess Patientsson",
        "OR-100482",
        "30.00 US dollars",
        "Card",
        "12 Aug 2026, 07:58 by Priya Ramanathan",
        "Copay, follow-up visit",
        "Captured",
    ] {
        receipt.says(says);
    }
    assert_eq!(
        visitor
            .find(Role::Table.named("What this payment paid"))
            .rows()
            .len(),
        1
    );
    assert!(print_button(&mut visitor).await.contains("Print receipt"));
    // Whose it is stands on the page and not in the address.
    assert!(!visitor.address().contains("Patientsson"));
}

#[tokio::test]
async fn the_list_says_which_receipts_no_longer_apply() {
    let office = office().await;
    let mut visitor = office.at(PAYMENTS).await;
    let names: Vec<_> = visitor
        .all(Role::Link)
        .iter()
        .map(|link| link.name())
        .collect();
    let recent: Vec<_> = names.iter().filter(|name| name.contains("RCP-")).collect();
    assert_eq!(recent.len(), 9);
    assert!(
        recent[0].contains("Patientsson, Tess RCP-70412 30.00 US dollars 12 Aug Card"),
        "{}",
        recent[0]
    );
    assert!(
        recent[7].contains("Stubbins, Dummonde RCP-70371 40.00 US dollars 16 Apr Reversed"),
        "{}",
        recent[7]
    );

    visitor.press(recent[7].as_str()).await;
    let receipt = visitor.find(Role::Dialog.named("Receipt RCP-70371"));
    receipt.says("Reversed, this receipt no longer applies");
    visitor.finds_no("Void payment");
    visitor.finds_no("Refund payment");
}

#[tokio::test]
async fn a_payment_that_never_arrived_is_owed_again() {
    let office = office().await;
    let (payment, statement) = (
        office.receipt("RCP-70399").await,
        office.statement(3_300).await,
    );
    let mut visitor = reading(&office, "RCP-70399").await;
    visitor.press("Void payment").await;
    let question = visitor.find(Role::AlertDialog.named("Void this payment?"));
    question.says("The $45.00 it paid is outstanding again.");
    // The question has an address, and the way back is the receipt.
    assert!(
        visitor.address().ends_with("ask=void"),
        "{}",
        visitor.address()
    );

    visitor.press("Void payment").await;
    assert_eq!(visitor.status(), 422);
    let says = "Say why. The reason stays with the payment.";
    assert_eq!(
        visitor.find("Why it is void").mistake().as_deref(),
        Some(says)
    );

    visitor.fill("Why it is void", "Returned by the bank");
    visitor.press("Void payment").await;
    // Nothing lies over what the page has to say.
    visitor.finds_no(Role::Dialog);
    visitor.sees("$45.00 voided");
    visitor.sees("Syntheta Fakeley owes it again on the visits it paid.");
    visitor.sees("Balance $78.00");
    let receipts = visitor.all(Role::Link);
    let this = receipts
        .iter()
        .find(|link| link.name().contains("RCP-70399"));
    this.unwrap().says("Reversed");
    let voided = office.receipt("RCP-70399").await;
    assert_eq!(voided.status, PaymentStatus::Voided);
    assert_eq!(voided.id, payment.id);
    // What was noted when it was taken is still there.
    assert_eq!(
        voided.note.as_deref(),
        Some("Check 2041. Returned by the bank")
    );
    assert_eq!(office.now(statement.id).await.balance_cents, 7_800);
}

#[tokio::test]
async fn a_refund_is_recorded_with_its_reason() {
    let office = office().await;
    let statement = office.statement(3_300).await;
    let mut visitor = reading(&office, "RCP-70399").await;
    visitor.press("Refund payment").await;
    let question = visitor.find(Role::AlertDialog.named("Refund this payment?"));
    question.says("moves no money itself");
    visitor.press("Keep payment").await;
    visitor.finds_no(Role::AlertDialog);
    visitor.find(Role::Dialog.named("Receipt RCP-70399"));
    assert_eq!(
        office.receipt("RCP-70399").await.status,
        PaymentStatus::Posted
    );

    visitor.press("Refund payment").await;
    visitor.fill("Why it is refunded", "Paid twice");
    visitor.press("Refund payment").await;
    visitor.sees("$45.00 refunded");
    let refunded = office.receipt("RCP-70399").await;
    assert_eq!(refunded.status, PaymentStatus::Refunded);
    assert_eq!(refunded.note.as_deref(), Some("Check 2041. Paid twice"));
    assert_eq!(office.now(statement.id).await.balance_cents, 7_800);
}

#[tokio::test]
async fn a_payment_is_taken_back_once() {
    let office = office().await;
    let mut first = reading(&office, "RCP-70399").await;
    let mut second = reading(&office, "RCP-70399").await;
    first.press("Void payment").await;
    second.press("Refund payment").await;
    first.fill("Why it is void", "Returned by the bank");
    second.fill("Why it is refunded", "Paid twice");
    first.press("Void payment").await;
    second.press("Refund payment").await;
    assert_eq!(second.status(), 422);
    second.does_not_see("$45.00 refunded");
    let payment = office.receipt("RCP-70399").await;
    assert_eq!(payment.status, PaymentStatus::Voided);
    // Asked about it once more, there is no question any more.
    let receipt = reading(&office, "RCP-70399").await;
    assert!(
        receipt.address().contains("receipt="),
        "{}",
        receipt.address()
    );
    let address = format!("{}&ask=refund", receipt.address());
    second.open(&address).await;
    second.finds_no(Role::AlertDialog);
    second.find(Role::Dialog.named("Receipt RCP-70399"));
}

#[tokio::test]
async fn whoever_presses_twice_voids_once_and_is_told_that_it_is_done() {
    let office = office().await;
    let payment = office.receipt("RCP-70399").await;
    let mut visitor = reading(&office, "RCP-70399").await;
    visitor.press("Void payment").await;
    visitor.fill("Why it is void", "Returned by the bank");
    visitor.press_twice("Void payment").await;
    visitor.sees("$45.00 voided");
    visitor.finds_no(Role::AlertDialog);
    let parts = Filter::default().is("paymentId", payment.id);
    let parts = office.demo.rows::<PaymentAllocation>(&parts).await.unwrap();
    let cents: i32 = parts.iter().map(|part| part.amount_cents).sum();
    assert_eq!((parts.len(), cents), (2, 0));
    assert_eq!(office.statement(7_800).await.balance_cents, 7_800);
}

#[tokio::test]
async fn a_reason_is_still_there_when_the_receipt_did_not_come() {
    let office = office().await;
    let payment = office.receipt("RCP-70399").await;
    let address = path::payment(payment.id);
    let there = office.demo.signed_in_as("biller").get(&address).await;
    let there: serde_json::Value = serde_json::from_str(&there.text()).unwrap();
    let mut visitor = reading(&office, "RCP-70399").await;
    visitor.press("Void payment").await;
    visitor.fill("Why it is void", "Returned by the bank");
    office.api.is_silent("GET", &address);
    visitor.press("Void payment").await;
    visitor.does_not_see("voided");
    assert_eq!(
        office.receipt("RCP-70399").await.status,
        PaymentStatus::Posted
    );
    office.api.answers("GET", &address, &there);
    visitor.press("Try again").await;
    visitor.sees("$45.00 voided");
    let note = office.receipt("RCP-70399").await.note;
    assert_eq!(note.as_deref(), Some("Check 2041. Returned by the bank"));
}

#[tokio::test]
async fn a_note_that_ends_with_a_full_stop_gets_no_second_one() {
    let office = office().await;
    let payment = office.receipt("RCP-70399").await;
    let biller = office.demo.signed_in_as("biller");
    let note = json!({ "note": "By post. " });
    let noted = biller.patch(&path::payment(payment.id), &note).await;
    assert_eq!(noted.status, 200);
    let mut visitor = reading(&office, "RCP-70399").await;
    visitor.press("Refund payment").await;
    visitor.fill("Why it is refunded", "Paid twice");
    visitor.press("Refund payment").await;
    let note = office.receipt("RCP-70399").await.note;
    assert_eq!(note.as_deref(), Some("By post. Paid twice"));
}

#[tokio::test]
async fn taking_back_is_refused_to_whoever_may_only_look() {
    let office = office().await;
    let payment = office.receipt("RCP-70399").await;
    let mut visitor = office.server.signed_in("front-desk");
    visitor
        .open(&format!("{PAYMENTS}?receipt={}&ask=void", payment.id))
        .await;
    visitor.fill("Why it is void", "Returned by the bank");
    visitor.press("Void payment").await;
    assert_eq!(visitor.status(), 422);
    visitor.sees("Your role does not include access to this screen.");
    assert_eq!(
        visitor.find("Why it is void").value(),
        "Returned by the bank"
    );
    assert_eq!(
        office.receipt("RCP-70399").await.status,
        PaymentStatus::Posted
    );
}

#[tokio::test]
async fn a_receipt_that_does_not_exist_has_no_page() {
    let office = office().await;
    let visitor = office.at(&format!("{PAYMENTS}?receipt={NOBODY}")).await;
    assert_eq!(visitor.status(), 404);
    // Nor has one that is gone when somebody takes it back.
    let payment = path::payment(office.receipt("RCP-70412").await.id);
    let mut visitor = reading(&office, "RCP-70412").await;
    visitor.press("Void payment").await;
    visitor.fill("Why it is void", "Returned by the bank");
    office.api.says("GET", &payment, 404, &json!({}));
    visitor.press("Void payment").await;
    assert_eq!(visitor.status(), 404);
}

fn taken(method: &str, status: &str, cents: i32) -> serde_json::Value {
    json!({
        "id": uuid::Uuid::from_u128(cents.unsigned_abs().into()),
        "patientId": null, "payerId": null, "remittanceId": null,
        "source": "PATIENT", "method": method, "status": status,
        "amountCents": cents, "currency": "USD", "reference": null, "adapterRef": null,
        "receivedAt": "2026-08-12T08:00:00.000Z", "postedAt": null, "postedById": null, "note": null,
        "createdAt": "2026-08-12T08:00:00.000Z", "updatedAt": "2026-08-12T08:00:00.000Z",
    })
}

#[tokio::test]
async fn the_day_is_summed_up_by_the_way_it_was_paid() {
    let (api, _, mut visitor) = stand_in().await;
    let payments = [
        taken("CASH", "POSTED", 1_010),
        taken("CARD", "POSTED", 3_000),
        taken("CARD", "POSTED", 2_050),
        taken("CHECK", "POSTED", 5),
        taken("ACH", "POSTED", 700),
        taken("EFT", "POSTED", 30),
    ];
    api.answers("GET", path::PAYMENTS, &page(&payments));
    visitor.open(PAYMENTS).await;
    let today = visitor.find(Role::Region.named("Taken today")).text();
    assert_eq!(
        today,
        "Today Taken today Card 50.50 US dollars Cash 10.10 US dollars Check 0.05 US dollars Bank transfer 7.30 US dollars Total 67.95 US dollars"
    );
    // Two kinds of transfer are one word, and one sum. Only what was taken from patients on this day and still stands is asked for.
    let asked = api.asked();
    let asked: Vec<_> = asked.iter().map(|asked| asked.address.as_str()).collect();
    let day = asked
        .iter()
        .find(|address| address.contains("status=POSTED"))
        .unwrap();
    assert!(day.contains("source=PATIENT"), "{day}");
    assert!(day.contains("from=2026-08-12T00%3A00%3A00.000Z"), "{day}");
    assert!(day.contains("to=2026-08-13T00%3A00%3A00.000Z"), "{day}");
    let recent = asked.iter().find(|address| address.contains("order=desc"));
    assert!(recent.unwrap().contains("pageSize=50"), "{recent:?}");
    // The last sum stands out.
    assert_eq!(
        markup(&mut visitor)
            .await
            .matches("or-money--total")
            .count(),
        1
    );
}

#[tokio::test]
async fn a_payment_says_what_it_was_and_how_it_was_paid() {
    let (api, _, mut visitor) = stand_in().await;
    let with = |mut payment: serde_json::Value, reference: &str| {
        payment["reference"] = json!(reference);
        payment
    };
    let payments = [
        with(taken("CHECK", "POSTED", 1_000), "10442"),
        with(taken("CARD", "POSTED", 2_000), "AUTH-99"),
        taken("CASH", "POSTED", -500),
    ];
    api.answers("GET", path::PAYMENTS, &page(&payments));
    visitor.open(PAYMENTS).await;
    let recent = visitor.find(Role::Region.named("Recent")).text();
    for says in [
        "10.00 US dollars 12 Aug Check 10442",
        "20.00 US dollars 12 Aug Card",
        "5.00 US dollars refund 12 Aug Cash",
    ] {
        assert!(recent.contains(says), "{recent}");
    }
}

/// Two people take the same payment back, each for a reason of their own.
#[tokio::test]
async fn whoever_comes_second_is_not_told_that_their_reason_was_recorded() {
    let office = office().await;
    let mut both = [
        reading(&office, "RCP-70399").await,
        reading(&office, "RCP-70399").await,
    ];
    for (visitor, why) in both.iter_mut().zip(["Returned by the bank", "Typed twice"]) {
        visitor.press("Void payment").await;
        visitor.fill("Why it is void", why);
    }
    let [first, second] = &mut both;
    first.press("Void payment").await;
    first.sees("$45.00 voided");
    second.press("Void payment").await;
    second.does_not_see("$45.00 voided");
    assert_eq!(second.status(), 422);
    let note = office.receipt("RCP-70399").await.note.unwrap();
    assert!(note.ends_with("Returned by the bank"), "{note}");
}

#[tokio::test]
async fn the_receipts_that_did_not_come_leave_the_desk_as_it_is() {
    let office = office().await;
    office.api.is_silent("GET", path::PAYMENTS);
    let visitor = office.at(PAYMENTS).await;
    assert_eq!(visitor.status(), 200);
    visitor.find("Allocate oldest first");
    assert_eq!(visitor.all(Role::Alert).len(), 2);
}

#[tokio::test]
async fn a_reason_has_the_room_that_the_note_leaves() {
    let office = office().await;
    let mut visitor = reading(&office, "RCP-70399").await;
    visitor.press("Void payment").await;
    visitor.fill("Why it is void", &"x".repeat(245));
    visitor.press("Void payment").await;
    assert_eq!(visitor.status(), 422);
    // The note says “Check 2041” already, and the reason stands after that.
    let said = "This reason is too long. There is room for 244 characters.";
    let mistake = visitor.find("Why it is void").mistake();
    assert_eq!(mistake.as_deref(), Some(said));
    visitor.fill("Why it is void", &"x".repeat(244));
    visitor.press("Void payment").await;
    visitor.sees("$45.00 voided");
}

/// Otherwise nobody could take the payment back, because the API has room for one note.
#[tokio::test]
async fn a_long_note_from_before_makes_room_for_the_reason() {
    let office = office().await;
    let payment = office.receipt("RCP-70399").await;
    let told = "Paid by cheque. ".repeat(16);
    let changed = office
        .demo
        .signed_in_as("biller")
        .patch(
            &path::payment(payment.id),
            &json!({ "note": told.trim_end() }),
        )
        .await;
    assert_eq!(changed.status, 200, "{}", changed.text());
    let mut visitor = reading(&office, "RCP-70399").await;
    visitor.press("Void payment").await;
    visitor.fill("Why it is void", &"x".repeat(101));
    visitor.press("Void payment").await;
    let said = "This reason is too long. There is room for 100 characters.";
    let mistake = visitor.find("Why it is void").mistake();
    assert_eq!(mistake.as_deref(), Some(said));
    visitor.fill("Why it is void", &"x".repeat(100));
    visitor.press("Void payment").await;
    visitor.sees("$45.00 voided");
    let note = office.receipt("RCP-70399").await.note.unwrap();
    let (before, reason) = note.split_once("… ").unwrap();
    assert!(told.starts_with(before), "{note}");
    assert_eq!((before.chars().count(), reason.len()), (154, 100));
}
