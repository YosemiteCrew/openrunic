//! The same pages for somebody who cannot open every account of the practice. They have what is open, say how much is not, and
//! never say that nothing is owed while they cannot know it.

use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::tables::financial::{
    Payment, PaymentAllocation, PaymentSource, StatementStatus,
};
use openrunic_database::tables::registration::Patient;
use serde_json::json;

use crate::support::{office, office_today};

const PAYMENTS: &str = "/billing/payments";
const STATEMENTS: &str = "/billing/statements";

/// What a page says about the accounts that it leaves out.
fn closed(count: usize) -> String {
    match count {
        1 => "1 more entry is in an account that is closed to you, so it is not shown here.".into(),
        _ => format!(
            "{count} more entries are in accounts that are closed to you, so they are not shown here."
        ),
    }
}

fn says_nothing_is_closed(visitor: &Visitor) {
    visitor.does_not_see("closed to you");
}

#[tokio::test]
async fn the_balances_that_are_open_are_listed_and_the_others_are_counted() {
    // Ages go by the clock of the computer.
    let office = office_today().await;
    let owing = |status| !matches!(status, StatementStatus::Paid | StatementStatus::WrittenOff);
    let statements = office.statements().await;
    let all = statements
        .iter()
        .filter(|one| owing(one.status) && one.balance_cents > 0)
        .count();
    let everything = office.at(STATEMENTS).await;
    assert_eq!(everything.all(Role::Row).len() - 1, all);
    says_nothing_is_closed(&everything);

    let mut visitor = office.only_at(&["RUNE"], STATEMENTS).await;
    let listed = visitor.all(Role::Row).len() - 1;
    assert!(0 < listed && listed < all, "{listed} of {all}");
    visitor.sees(&closed(all - listed));
    visitor.sees("everybody who works at a site where the patient has ever been");
    // An age without a balance of theirs has none that they can open, and the page says both.
    visitor.open(&format!("{STATEMENTS}?bucket=91")).await;
    visitor.sees("No balances in 91 days and over");
    visitor.sees(&closed(all - listed));

    // Nobody can say that nothing is owed when all of it is closed.
    let visitor = office.only_at(&[], STATEMENTS).await;
    visitor.sees(&closed(all));
    visitor.does_not_see("No balances");

    // What was paid is not on the page for anybody, so nobody is told that it is missing.
    office.pays_everything().await;
    let visitor = office.only_at(&[], STATEMENTS).await;
    says_nothing_is_closed(&visitor);
    visitor.sees("No balances");
}

#[tokio::test]
async fn a_payment_can_be_taken_from_whoever_has_an_open_account() {
    let office = office().await;
    let taken = office.payments().await;
    let by_patients = |one: &&_| {
        let one: &&Payment = one;
        matches!(one.source, PaymentSource::Patient | PaymentSource::Adapter)
    };
    let taken = taken.iter().filter(by_patients).count();
    says_nothing_is_closed(&office.at(PAYMENTS).await);

    let visitor = office.only_at(&["SPR"], PAYMENTS).await;
    let paying = visitor.find("Patient");
    assert!(!paying.all(Role::Option).is_empty());
    // They were registered at another site.
    visitor.does_not_see("Name not available to you");
    visitor.sees("more entries are in accounts that are closed to you");
    let receipts = visitor.all(Role::Link);
    let receipts = receipts.iter().filter(|link| link.name().contains("RCP-"));
    let receipts = receipts.count();
    assert!(0 < receipts && receipts < taken, "{receipts} of {taken}");
    visitor.sees(&closed(taken - receipts));

    // Without a single open account the page says no more than that.
    let visitor = office.only_at(&[], PAYMENTS).await;
    visitor.sees(&closed(taken));
    visitor.does_not_see("No balances to collect");
    visitor.does_not_see("No payments yet");
    visitor.does_not_see("Nothing has been taken today.");
}

#[tokio::test]
async fn a_receipt_says_that_a_part_of_it_was_for_somebody_else() {
    let office = office().await;
    let visitor = office.only_at(&["SPR"], PAYMENTS).await;
    let receipts = visitor.all(Role::Link);
    let one = receipts.iter().find(|link| link.name().contains("RCP-"));
    let there = one.unwrap().attribute("href").unwrap().to_owned();
    let read = async || office.only_at(&["SPR"], &there).await;
    let table = Role::Table.named("What this payment paid");
    let before = read().await;
    says_nothing_is_closed_in(&before);
    let parts = before.find(table).rows().len();

    // Nobody looks after a patient who has never been here.
    let guest = json!({
        "mrn": "OR-909090",
        "givenName": "Testina",
        "familyName": "Newcomer",
        "birthDate": "1990-01-01",
    });
    let guest: Patient = office.demo.insert(&guest).await.unwrap();
    let number = one.unwrap().name();
    let payments = office.payments().await;
    let payment = payments.iter().find(|payment| {
        payment
            .reference
            .as_ref()
            .is_some_and(|reference| number.contains(reference.as_str()))
    });
    let part = json!({
        "paymentId": payment.unwrap().id,
        "patientId": guest.id,
        "amountCents": 100,
    });
    office
        .demo
        .insert::<PaymentAllocation>(&part)
        .await
        .unwrap();
    let after = read().await;
    assert_eq!(after.find(table).rows().len(), parts);
    after.find(Role::Dialog).says(&closed(1));

    // All of the next one was for somebody else. That is not the same as for nobody.
    let nothing = "This payment has not been applied to a visit.";
    let payer = payment.unwrap().patient_id;
    let another = json!({
        "patientId": payer, "source": "PATIENT", "method": "CASH", "status": "POSTED",
        "amountCents": 100, "receivedAt": payment.unwrap().received_at,
    });
    let another: Payment = office.demo.insert(&another).await.unwrap();
    let there = format!("{PAYMENTS}?receipt={}", another.id);
    let read = async || office.only_at(&["SPR"], &there).await;
    read().await.find(Role::Dialog).says(nothing);
    let part = json!({
        "paymentId": another.id, "patientId": guest.id, "amountCents": 100,
    });
    office
        .demo
        .insert::<PaymentAllocation>(&part)
        .await
        .unwrap();
    let receipt = read().await;
    receipt.find(Role::Dialog).says(&closed(1));
    receipt.does_not_see(nothing);
}

fn says_nothing_is_closed_in(visitor: &Visitor) {
    let receipt = visitor.find(Role::Dialog).text();
    assert!(!receipt.contains("closed to you"), "{receipt}");
}
