//! A receipt, taking a payment back, and what was taken today.

use openrunic_api_payments::path;
use openrunic_app_core::testing::{Element, Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::financial::{
    ClaimLine, Payment, PaymentAllocation, PaymentSource, PaymentStatus, Statement,
};
use serde_json::{Value, json};
use uuid::Uuid;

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
    let names: Vec<_> = visitor.all(Role::Link).iter().map(Element::name).collect();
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
    question.says(
        "What the $45.00 paid is outstanding again, except for what was cancelled or voided since or costs less by now.",
    );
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
    visitor.sees(
        "Syntheta Fakeley owes it again on the visits it paid, except for what was cancelled or voided since or costs less by now.",
    );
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

/// Whoever counts cash and takes a payment back in between goes on with cash, whichever way they leave the question.
#[tokio::test]
async fn a_look_at_a_receipt_and_taking_it_back_keep_the_method() {
    let office = office().await;
    let payment = office.receipt("RCP-70399").await.id;
    let there = format!("{PAYMENTS}?method=CASH&receipt={payment}");
    let mut visitor = office.at(&there).await;
    visitor.press(Role::Link.named("Close")).await;
    assert!(visitor.find("Cash").is_on());

    visitor.open(&there).await;
    visitor.press("Refund payment").await;
    visitor.press("Keep payment").await;
    visitor.press("Refund payment").await;
    visitor.press("Refund payment").await;
    assert_eq!(visitor.status(), 422);
    visitor.fill("Why it is refunded", "Paid twice");
    office.api.is_silent("GET", &path::payment(payment));
    visitor.press("Refund payment").await;
    visitor.does_not_see("$45.00 refunded");
    let read = office.demo.signed_in_as("biller");
    let read = read.get(&path::payment(payment)).await.text();
    let read: serde_json::Value = serde_json::from_str(&read).unwrap();
    office.api.answers("GET", &path::payment(payment), &read);
    visitor.press("Try again").await;
    visitor.sees("$45.00 refunded");
    assert!(visitor.find("Cash").is_on());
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

/// An API that is older than the page does not know the reason by this name, and refuses it.
#[tokio::test]
async fn a_reason_that_is_not_taken_is_still_there_and_nothing_is_recorded() {
    let unknown = json!({
        "type": "about:blank", "title": "Unprocessable Content", "status": 422,
        "detail": "The request is not valid.",
        "errors": [{ "path": "", "message": "Unrecognized key: \"reason\"" }],
    });
    for (undo, why) in [
        ("Void payment", "Why it is void"),
        ("Refund payment", "Why it is refunded"),
    ] {
        let office = office().await;
        let payment = office.receipt("RCP-70399").await;
        let step = match undo {
            "Void payment" => path::void_payment(payment.id),
            _ => path::refund_payment(payment.id),
        };
        office.api.says("POST", &step, 422, &unknown);
        let mut visitor = reading(&office, "RCP-70399").await;
        visitor.press(undo).await;
        visitor.fill(why, "Returned by the bank");
        visitor.press(undo).await;
        assert_eq!(visitor.status(), 422);
        assert_eq!(visitor.find(why).value(), "Returned by the bank");
        // The note is not sent along, so an API that takes both cannot put the one in the place of the other.
        let sent = office.api.took("POST", &step).json();
        assert_eq!(sent["reason"], "Returned by the bank");
        assert_eq!(sent.get("note"), None);
        let now = office.receipt("RCP-70399").await;
        assert_eq!(now.status, PaymentStatus::Posted);
        assert_eq!(now.note.as_deref(), Some("Check 2041"));
    }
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
        "receivedAt": "2026-08-12T08:00:00.000Z", "postedAt": null, "postedById": null,
        "note": null,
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

/// Nobody here knows what an amount in one currency is worth in another, so every sum has one for each.
#[tokio::test]
async fn what_was_taken_in_two_currencies_is_two_amounts() {
    let (api, _, mut visitor) = stand_in().await;
    let mut in_euros = taken("CARD", "POSTED", 3_800);
    in_euros["currency"] = json!("EUR");
    let payments = [
        taken("CARD", "POSTED", 8_450),
        in_euros,
        taken("CASH", "POSTED", 500),
    ];
    api.answers("GET", path::PAYMENTS, &page(&payments));
    visitor.open(PAYMENTS).await;
    let today = visitor.find(Role::Region.named("Taken today")).text();
    assert_eq!(
        today,
        "Today Taken today Card 38.00 euros 84.50 US dollars Cash 5.00 US dollars Total 38.00 euros 89.50 US dollars"
    );
}

/// The names of the receipts in the list, from the top.
fn recent(visitor: &Visitor) -> Vec<String> {
    let recent = visitor.find(Role::Region.named("Recent"));
    let receipts = recent.all(Role::Link);
    receipts.iter().map(Element::name).collect()
}

/// Whoever pays through a payment service comes to the desk with a question about it like anybody else.
#[tokio::test]
async fn a_payment_that_came_through_a_payment_service_has_a_receipt_like_any_other() {
    let office = office().await;
    let mut visitor = office.at(PAYMENTS).await;
    let today = |visitor: &Visitor| visitor.find(Role::Region.named("Taken today")).text();
    let at_the_desk = today(&visitor);
    let patient = office.statement(31_000).await.patient_id;
    let biller = office.demo.signed_in_as("biller");
    for (cents, day) in [(2_500, "2026-08-12"), (1_700, "2026-04-17")] {
        let payment = json!({
            "patientId": patient, "source": "ADAPTER", "method": "CARD", "status": "POSTED",
            "amountCents": cents, "adapterRef": format!("test-{cents}"),
            "receivedAt": format!("{day}T09:00:00.000Z"),
        });
        assert_eq!(biller.post(path::PAYMENTS, &payment).await.status, 201);
    }
    visitor.open(PAYMENTS).await;
    let recent = recent(&visitor);
    assert_eq!(recent.len(), 11, "{recent:?}");
    assert!(
        recent[0].contains("Stubbins, Dummonde") && recent[0].contains("25.00 US dollars 12 Aug"),
        "{recent:?}"
    );
    // Each stands where its day is, and not behind those that were taken at the desk.
    assert!(recent[8].contains("17.00 US dollars 17 Apr"), "{recent:?}");
    assert!(recent[9].contains("RCP-70371"), "{recent:?}");
    // Nobody at the desk has taken it.
    assert_eq!(today(&visitor), at_the_desk);

    visitor.press("Open the last receipt").await;
    visitor.find(Role::Dialog).says("25.00 US dollars");
    visitor.press("Refund payment").await;
    visitor.press("Keep payment").await;
    visitor.press("Void payment").await;
    visitor.fill("Why it is void", "Returned by the bank");
    visitor.press("Void payment").await;
    visitor.sees("$25.00 voided");
    let payments = office.payments().await.into_iter();
    let voided: Vec<_> = payments
        .filter(|payment| payment.source == PaymentSource::Adapter)
        .map(|payment| (payment.amount_cents, payment.status))
        .collect();
    let expected = [
        (2_500, PaymentStatus::Voided),
        (1_700, PaymentStatus::Posted),
    ];
    assert_eq!(voided, expected);
}

/// A payment service also records what has not come yet and what never did. In the list that must not look like money.
#[tokio::test]
async fn a_payment_that_has_not_come_says_so_in_the_list_and_on_its_receipt() {
    let office = office().await;
    let patient = office.statement(31_000).await.patient_id;
    let biller = office.demo.signed_in_as("biller");
    for (cents, status, time, says) in [
        (2_500, None, "09:00", "Not posted yet"),
        (1_700, Some("FAILED"), "09:30", "Failed, no money was taken"),
    ] {
        let mut payment = json!({
            "patientId": patient, "source": "ADAPTER", "method": "CARD", "amountCents": cents,
            "receivedAt": format!("2026-08-12T{time}:00.000Z"),
        });
        if let Some(status) = status {
            payment["status"] = json!(status);
        }
        assert_eq!(biller.post(path::PAYMENTS, &payment).await.status, 201);
        let mut visitor = office.at(PAYMENTS).await;
        let newest = recent(&visitor).remove(0);
        assert!(newest.ends_with(&format!("12 Aug {says}")), "{newest}");
        visitor.press("Open the last receipt").await;
        visitor.find(Role::Dialog).says(says);
        visitor.finds_no("Void payment");
        visitor.finds_no("Refund payment");
    }
}

/// Fifty stand beside the form, and those are the newest of both kinds. Half a list would look like all of it.
#[tokio::test]
async fn the_newest_fifty_of_both_kinds_are_listed_or_none_of_them() {
    let (api, _, mut visitor) = stand_in().await;
    visitor.open(PAYMENTS).await;
    let asked = api.asked();
    let of = |source: &str| {
        let mut asked = asked.iter().map(|asked| asked.address.clone());
        let is_it = |address: &String| address.contains(source) && address.contains("order=desc");
        asked.find(is_it).unwrap()
    };
    let at = |cents: i32, time: &str| {
        let mut payment = taken("CARD", "POSTED", cents);
        payment["receivedAt"] = json!(format!("2026-08-12T{time}.000Z"));
        payment
    };
    let desk: Vec<_> = (0..50)
        .map(|at_desk| at(100 + at_desk, "08:00:00"))
        .collect();
    let service = [at(9_000, "09:00:00"), at(9_100, "07:00:00")];
    api.answers("GET", &of("source=PATIENT"), &page(&desk));
    api.answers("GET", &of("source=ADAPTER"), &page(&service));
    visitor.open(PAYMENTS).await;
    let receipts = recent(&visitor);
    assert_eq!(receipts.len(), 50);
    assert!(receipts[0].contains("90.00 US dollars"), "{}", receipts[0]);
    assert!(!receipts.iter().any(|receipt| receipt.contains("91.00")));

    for source in ["source=PATIENT", "source=ADAPTER"] {
        api.is_silent("GET", &of(source));
        visitor.open(PAYMENTS).await;
        visitor.finds_no(Role::Region.named("Recent"));
        visitor.sees("so recent payments did not load");
        api.answers("GET", &of(source), &page(&[]));
    }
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
async fn a_reason_has_room_whatever_the_note_says() {
    let office = office().await;
    let mut visitor = reading(&office, "RCP-70399").await;
    visitor.press("Void payment").await;
    visitor.fill("Why it is void", &"x".repeat(257));
    visitor.press("Void payment").await;
    assert_eq!(visitor.status(), 422);
    let said = "This reason is too long. There is room for 256 characters.";
    let mistake = visitor.find("Why it is void").mistake();
    assert_eq!(mistake.as_deref(), Some(said));
    let why = "x".repeat(256);
    visitor.fill("Why it is void", &why);
    visitor.press("Void payment").await;
    visitor.sees("$45.00 voided");
    let note = office.receipt("RCP-70399").await.note;
    assert_eq!(note, Some(format!("Check 2041. {why}")));
}

/// What is paid for a claim names what is on that claim. What is paid beside it for a charge is named as well, and all of it in the
/// order in which it was paid. Without a claim each charge is named, also when it is the same service.
#[tokio::test]
async fn a_receipt_names_each_service_of_a_visit_once() {
    const BOTH: &str = "Ear wax removal, Giving a vaccine";
    const EACH: &str = "Ear wax removal, Giving a vaccine, Giving a vaccine";
    let on_a_claim = [(Some(0), BOTH), (Some(1), BOTH), (None, EACH)];
    for (on_a_claim, says) in on_a_claim {
        let office = office().await;
        let statement = office.statement(3_300).await;
        let charges = office.charges_more_since(&statement).await;
        if let Some(place) = on_a_claim {
            let claim = office.claims(&[charges[place]]).await;
            office.decides(claim, [8_300, 1_000][place]).await;
        } else {
            office.gives_a_vaccine_too(charges[0], 500).await;
        }
        let open = if on_a_claim.is_some() { 48 } else { 53 };
        let mut visitor = office.at(PAYMENTS).await;
        visitor.choose("Patient", "Fakeley, Syntheta $33.00");
        visitor.leave("Patient").await;
        visitor.fill("Amount", &open.to_string());
        visitor.press("Allocate oldest first").await;
        visitor.press("Take payment").await;
        let receipt = format!("Applied 11 Jun 2026 {says} {open}.00 US dollars Void");
        visitor.find(Role::Dialog).says(&receipt);
    }
}

/// Money that was given back is recorded as a payment of less than nothing, and a payment for one service can take something back for
/// another. The receipt has all of it, so its lines come to what was paid. They still say so when the payment is taken back, for
/// which the API writes an opposite of each part. Release 0.5.0 wrote none, so nothing of such a payment is left out, also when
/// its own parts come to nothing.
#[tokio::test]
async fn a_receipt_says_for_what_money_came_and_for_what_it_went_back() {
    const EAR: &str = "12 Jun 2026|Ear wax removal";
    const VACCINE: &str = "11 Jun 2026|Giving a vaccine";
    let office = office().await;
    let statement = office.statement(3_300).await;
    let [ear, vaccine] = office.charges_more_since(&statement).await;
    let part = |charge, cents| json!({ "chargeItemId": charge, "amountCents": cents });
    // A program can say when a part was applied. That can be before the one it says first, and after all of it was taken back.
    let at = |mut part: Value, instant| {
        part["appliedAt"] = json!(instant);
        part
    };
    for (parts, lines) in [
        (
            vec![part(ear, -2_000)],
            vec![format!("{EAR}|20.00 US dollars refund")],
        ),
        (
            vec![
                at(part(ear, 2_500), "2027-01-05T08:00:00Z"),
                at(part(vaccine, -500), "2026-12-20T08:00:00Z"),
            ],
            vec![
                format!("{VACCINE}|5.00 US dollars refund"),
                format!("{EAR}|25.00 US dollars"),
            ],
        ),
        // Nothing came in all, only from one service to the other.
        (
            vec![part(vaccine, 500), part(ear, -500)],
            vec![
                format!("{VACCINE}|5.00 US dollars"),
                format!("{EAR}|5.00 US dollars refund"),
            ],
        ),
        // Corrected in the same payment.
        (
            vec![part(ear, 500), part(ear, -500)],
            vec![
                format!("{EAR}|5.00 US dollars"),
                format!("{EAR}|5.00 US dollars refund"),
            ],
        ),
    ] {
        let biller = office.demo.signed_in_as("biller");
        for back in [path::void_payment, path::refund_payment] {
            let id = from_a_program(&office, &statement, parts.clone()).await;
            assert_eq!(what_it_paid(&office, id).await, lines);
            let answer = biller.post(&back(id), &json!({ "settles": true })).await;
            assert_eq!(answer.status, 200, "{answer}");
            assert_eq!(what_it_paid(&office, id).await, lines);
        }
    }
    let claims = [office.claims(&[ear]).await, office.claims(&[vaccine]).await];
    let on_them = Filter::default().is_one_of("claimId", claims);
    let on_them = office.demo.rows::<ClaimLine>(&on_them).await.unwrap();
    let on_them = [on_them[0].id, on_them[1].id];
    for (of, [one, other], back) in [
        ("chargeItemId", [ear, vaccine], 500),
        ("chargeItemId", [ear, ear], 500),
        ("chargeItemId", [ear, ear], 300),
        ("claimId", claims, 500),
        ("claimLineId", on_them, 500),
    ] {
        let part = |id, cents| json!({ of: id, "amountCents": cents });
        let parts = vec![part(one, 500), part(other, -back)];
        let id = from_a_program(&office, &statement, parts).await;
        let lines = what_it_paid(&office, id).await;
        assert_eq!(lines.len(), 2, "{lines:?}");
        let is_named = |line: &String| [EAR, VACCINE].iter().any(|name| line.starts_with(name));
        assert!(lines.iter().all(is_named), "{lines:?}");
        for status in ["VOIDED", "REFUNDED"] {
            let as_in_0_5_0 = json!({ "status": status });
            office.changes::<Payment>(id, &as_in_0_5_0).await;
            assert_eq!(what_it_paid(&office, id).await, lines);
        }
    }
}

/// A program can say of a part of a payment which claim it is for, and which service on that. The receipt names each service that
/// was paid for, and each of them once. Another one can have the same name.
#[tokio::test]
async fn a_receipt_names_each_service_on_a_claim_once_whatever_the_parts_say() {
    const ONE: &str = "Giving a vaccine";
    const BOTH: &str = "Giving a vaccine, Giving a vaccine";
    let office = office().await;
    let statement = office.statement(3_300).await;
    let [told, vaccine] = office.charges_more_since(&statement).await;
    let other = office.gives_a_vaccine_too(told, 500).await;
    let claim = office.claims(&[vaccine, other]).await;
    office.decides(claim, 1_500).await;
    let whole = |cents| json!({ "claimId": claim, "amountCents": cents });
    let part = |charge| json!({ "claimId": claim, "chargeItemId": charge, "amountCents": 200 });
    for (parts, names) in [
        ([whole(100), part(vaccine)], BOTH),
        ([part(vaccine), whole(100)], BOTH),
        ([part(vaccine), part(other)], BOTH),
        ([part(vaccine), part(vaccine)], ONE),
    ] {
        let id = from_a_program(&office, &statement, parts.to_vec()).await;
        let lines = what_it_paid(&office, id).await;
        let [line] = &lines[..] else {
            panic!("{lines:?}");
        };
        assert!(line.starts_with(&format!("11 Jun 2026|{names}|")), "{line}");
    }
}

/// Has another program record a payment of the patient on this statement, in these parts.
async fn from_a_program(office: &Office, statement: &Statement, mut parts: Vec<Value>) -> Uuid {
    let id = Uuid::now_v7();
    for part in &mut parts {
        part["patientId"] = json!(statement.patient_id);
    }
    let cents = parts.iter().map(|part| part["amountCents"].as_i64());
    let payment = json!({
        "id": id, "patientId": statement.patient_id, "source": "PATIENT", "method": "CASH",
        "status": "POSTED", "amountCents": cents.sum::<Option<i64>>(), "allocations": parts,
        "settles": true,
    });
    let biller = office.demo.signed_in_as("biller");
    let answer = biller.post(path::PAYMENTS, &payment).await;
    assert_eq!(answer.status, 201, "{answer}");
    id
}

/// The lines of its receipt.
async fn what_it_paid(office: &Office, payment: Uuid) -> Vec<String> {
    let visitor = office.at(&format!("{PAYMENTS}?receipt={payment}")).await;
    let table = visitor.find(Role::Table.named("What this payment paid"));
    let rows = table.rows();
    rows.iter().map(|row| row.join("|")).collect()
}

#[tokio::test]
async fn nothing_of_a_long_note_is_lost() {
    for undo in ["Void payment", "Refund payment"] {
        let office = office().await;
        let payment = office.receipt("RCP-70399").await;
        // As long as the API lets a note be.
        let told = "Paid by cheque. ".repeat(16);
        let told = format!("{}!", told.trim_end());
        assert_eq!(told.chars().count(), 256);
        let note = json!({ "note": told });
        let biller = office.demo.signed_in_as("biller");
        let changed = biller.patch(&path::payment(payment.id), &note).await;
        assert_eq!(changed.status, 200, "{}", changed.text());
        let mut visitor = reading(&office, "RCP-70399").await;
        visitor.press(undo).await;
        let (why, done) = match undo {
            "Void payment" => ("Why it is void", "$45.00 voided"),
            _ => ("Why it is refunded", "$45.00 refunded"),
        };
        visitor.fill(why, "Returned by the bank");
        visitor.press(undo).await;
        visitor.sees(done);
        let note = office.receipt("RCP-70399").await.note;
        assert_eq!(note, Some(format!("{told} Returned by the bank")));
    }
}
