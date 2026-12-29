//! What payers say they paid, and the payment that is made of it.

use openrunic_api_claims::path;
use openrunic_api_claims::remittances::RemittanceLineAnswer;
use openrunic_api_core::Page;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::Filter;
use openrunic_database::tables::financial::{
    Claim, Payment, PaymentAllocation, PaymentMethod, Remittance, RemittanceLine, RemittanceStatus,
};
use openrunic_i18n::Language;
use serde_json::{Value, json};

use crate::support::{Office, amounts, names, nothing, office, stand_in};

const REMITTANCE: &str = "/billing/remittance";
const POST: &str = "Post the payment";
const ONLY: &str = "Exceptions only";

async fn remittance(office: &Office, number: &str) -> Remittance {
    let all = office.every::<Remittance>().await;
    let has = |one: &Remittance| one.check_or_eft_number.as_deref() == Some(number);
    all.into_iter().find(has).unwrap()
}

/// The address of the one with this number.
async fn there(office: &Office, number: &str) -> String {
    format!(
        "{REMITTANCE}?advice={}",
        remittance(office, number).await.id
    )
}

/// Has the API take in a remittance, and gives the address at which it is open.
async fn received(office: &Office, new: &Value) -> String {
    let biller = office.demo.signed_in_as("biller");
    assert_eq!(biller.post(path::REMITTANCES, new).await.status, 201);
    there(office, new["checkOrEftNumber"].as_str().unwrap()).await
}

/// The rows of a table without its heads.
fn rows(visitor: &Visitor, table: &str) -> Vec<Vec<String>> {
    visitor.find(Role::Table.named(table)).rows()
}

#[tokio::test]
async fn the_latest_remittance_is_open_and_says_how_much_of_it_fits() {
    let office = office().await;
    let visitor = office.biller(REMITTANCE).await;
    visitor.find(Role::Heading.named("Remittance EFT-8841207"));
    let summary = visitor.find(Role::Region.named("Posting summary"));
    for text in [
        "396.00",
        "5 service lines",
        "40",
        "2 of 5 lines",
        "3",
        "Needs a decision",
        "Left for patients to pay",
    ] {
        summary.says(text);
    }
    let one = remittance(&office, "EFT-8841207").await;
    let lines: Vec<RemittanceLine> = office.rows("remittanceId", one.id).await;
    let paid: i64 = lines.iter().map(|line| i64::from(line.paid_cents)).sum();
    let left: i64 = lines
        .iter()
        .map(|line| i64::from(line.patient_responsibility_cents))
        .sum();
    assert_eq!(amounts(&summary.text()), [paid, left]);
}

#[tokio::test]
async fn the_exceptions_stand_before_the_ledger_with_the_code_of_the_payer() {
    let office = office().await;
    let visitor = office.biller(REMITTANCE).await;
    let tables = names(&visitor, Role::Table);
    assert_eq!(tables, ["Exception queue", "Service lines on EFT-8841207"]);
    let exceptions = rows(&visitor, "Exception queue");
    let claims: Vec<_> = exceptions.iter().map(|row| row[0].as_str()).collect();
    assert_eq!(claims, ["CLM-24045", "CLM-24061", "CLM-24046"]);
    assert_eq!(rows(&visitor, "Service lines on EFT-8841207").len(), 5);
    assert!(exceptions[1][8].contains("CO-16"), "{:?}", exceptions[1]);
}

#[tokio::test]
async fn a_difference_is_a_word_and_an_amount() {
    let office = office().await;
    let visitor = office.biller(REMITTANCE).await;
    let ledger = rows(&visitor, "Service lines on EFT-8841207");
    let verdict = |claim: &str| {
        let row = ledger.iter().find(|row| row[0] == claim).unwrap();
        (row[8].clone(), amounts(&row[8]))
    };
    let (words, cents) = verdict("CLM-24044");
    assert!(words.contains("Matched"), "{words}");
    assert_eq!(cents, [0]);
    // The claim expects 96.00, and 78.00 came.
    let (words, cents) = verdict("CLM-24045");
    assert!(words.contains("Underpaid"), "{words}");
    assert_eq!(cents, [1_800]);
    let (words, cents) = verdict("CLM-24046");
    assert!(words.contains("Underpaid"), "{words}");
    assert_eq!(cents, [11_300]);
    // The payer refused it, and the claim says so as well. There is no difference, and nobody would call it matched.
    let (words, cents) = verdict("CLM-24061");
    assert!(words.contains("Refused"), "{words}");
    assert!(
        !words.contains("Matched") && !words.contains("Underpaid"),
        "{words}"
    );
    assert!(cents.is_empty(), "{words}");
    // What is wrong with the payment is one thing, and that nobody has found the claim is another.
    for (claim, is_matched) in [
        ("CLM-24044", true),
        ("CLM-24045", false),
        ("CLM-24061", false),
    ] {
        let (words, _) = verdict(claim);
        assert_eq!(words.contains("Not matched"), !is_matched, "{words}");
    }
}

/// Posting gives nothing to such a line, so nobody may read that everything is settled.
#[tokio::test]
async fn a_line_that_is_matched_to_no_claim_is_an_exception() {
    let office = office().await;
    let payer = office.claim("CLM-24045").await.payer_id;
    let new = json!({
        "payerId": payer, "checkOrEftNumber": "EFT-90214", "totalPaidCents": 5_000,
        "lines": [{
            "sequence": 1, "matched": true, "code": "DEMO-VISIT-20", "chargedCents": 5_000, "allowedCents": 5_000,
            "paidCents": 5_000,
        }],
    });
    let mut visitor = office.biller(&received(&office, &new).await).await;
    visitor.press("Read the lines").await;
    visitor.sees("0 of 1 lines matched a claim.");
    let exceptions = rows(&visitor, "Exception queue");
    assert!(exceptions[0][8].contains("Not matched"), "{exceptions:?}");
    visitor.press(POST).await;
    visitor.sees("1 line is not matched to a claim and is left out.");
    visitor.press(Role::Button.named(POST)).await;
    visitor.sees("1 line was left out.");
    let summary = visitor.find(Role::Region.named("Posting summary"));
    assert!(
        !summary.text().contains("Posted in full"),
        "{}",
        summary.text()
    );
}

/// Both lines have their claim, so the money is handed out. What is wrong with them is still for somebody to settle with
/// the payer, and stays so after the money is posted.
#[tokio::test]
async fn what_was_refused_or_paid_too_little_is_an_exception_before_and_after_posting() {
    let office = office().await;
    let (refused, short) = (
        office.claim("CLM-24061").await,
        office.claim("CLM-24045").await,
    );
    let line = |claim: &Claim,
                sequence: i32,
                code: &str,
                [charged, allowed, paid, left]: [i32; 4]| {
        json!({
            "claimId": claim.id, "matched": true, "sequence": sequence, "code": code, "chargedCents": charged,
            "allowedCents": allowed, "paidCents": paid, "patientResponsibilityCents": left,
            "adjustmentGroupCode": "CO", "adjustmentReasonCode": if paid == 0 { "16" } else { "45" },
        })
    };
    let new = json!({
        "payerId": refused.payer_id,
        "checkOrEftNumber": "EFT-90213",
        "totalPaidCents": 7_800,
        "lines": [
            line(&refused, 1, "DEMO-WOUND-1", [21_400, 0, 0, 0]),
            // The claim expects 96.00.
            line(&short, 2, "DEMO-VISIT-20", [12_800, 11_600, 7_800, 3_800]),
        ],
    });
    let mut visitor = office.biller(&received(&office, &new).await).await;
    visitor.press("Read the lines").await;
    visitor.sees("2 of 2 lines matched a claim.");
    let are_exceptions = |visitor: &Visitor| {
        let exceptions = rows(visitor, "Exception queue");
        let shown: Vec<_> = exceptions
            .iter()
            .map(|row| (&*row[0], amounts(&row[8])))
            .collect();
        assert_eq!(shown, [("CLM-24061", vec![]), ("CLM-24045", vec![1_800])]);
        for (row, word) in exceptions.iter().zip(["Refused", "Underpaid"]) {
            assert!(row[8].contains(word), "{row:?}");
            assert!(!row[8].contains("Not matched"), "{row:?}");
        }
        let summary = visitor.find(Role::Region.named("Posting summary"));
        summary.says("Needs a decision");
        visitor.does_not_see("matched its claim");
        visitor.does_not_see("left out");
        let list = visitor.all(Role::Link);
        let mut list = list.iter();
        let entry = list.find(|link| link.text().contains("EFT-90213"));
        entry.unwrap().says("2 exceptions");
    };
    are_exceptions(&visitor);
    visitor.press(POST).await;
    visitor.press(Role::Button.named(POST)).await;
    visitor.sees("Remittance posted");
    are_exceptions(&visitor);
    visitor.tick(ONLY);
    visitor.press("Filter the list").await;
    visitor.sees("EFT-90213");
    let one = remittance(&office, "EFT-90213").await;
    assert_eq!(one.exception_count, 2);
    let payment: Payment = office.rows("remittanceId", one.id).await.remove(0);
    let parts: Vec<PaymentAllocation> = office.rows("paymentId", payment.id).await;
    let parts: Vec<_> = parts.iter().map(|part| part.amount_cents).collect();
    assert_eq!(parts, [7_800]);
}

/// The copay and the deductible are what the patient owes. The payer has done what it had to.
#[tokio::test]
async fn what_is_left_to_the_patient_is_no_exception() {
    let office = office().await;
    let claim = office.claim("CLM-24098").await;
    let new = json!({
        "payerId": claim.payer_id,
        "checkOrEftNumber": "EFT-90214",
        "totalPaidCents": 0,
        "lines": [{
            "claimId": claim.id, "matched": true, "sequence": 1, "code": "DEMO-VISIT-30", "chargedCents": 18_600,
            "allowedCents": 18_000, "paidCents": 0, "patientResponsibilityCents": 18_000,
            "adjustmentGroupCode": "PR", "adjustmentReasonCode": "1",
        }],
    });
    let mut visitor = office.biller(&received(&office, &new).await).await;
    visitor.press("Read the lines").await;
    visitor.find(Role::Heading.named("Nothing to work"));
    visitor.sees("Every line on EFT-90214 matched its claim.");
    assert_eq!(remittance(&office, "EFT-90214").await.exception_count, 0);
}

#[tokio::test]
async fn the_amounts_of_a_line_are_what_the_payer_wrote() {
    let office = office().await;
    let visitor = office.biller(REMITTANCE).await;
    let ledger = rows(&visitor, "Service lines on EFT-8841207");
    let of = |claim: &str| {
        let row = ledger.iter().find(|row| row[0] == claim).unwrap();
        amounts(&row[3..8].join(" "))
    };
    // Billed, allowed, paid, taken off by the contract, and left to the patient.
    assert_eq!(of("CLM-24044"), [18_600, 18_000, 14_200, 600, 3_800]);
    assert_eq!(of("CLM-24061"), [21_400, 0, 0, 21_400, 0]);
    // The payer allows more than was asked for, so its contract takes nothing off.
    assert_eq!(of("CLM-24046"), [17_200, 18_300, 4_500, 0, 2_500]);
}

#[tokio::test]
async fn one_without_exceptions_has_nothing_to_work() {
    let office = office().await;
    let visitor = office.biller(&there(&office, "EFT-8839002").await).await;
    visitor.find(Role::Heading.named("Nothing to work"));
    visitor.sees("Every line on EFT-8839002 matched its claim.");
    visitor.sees("3 of 3 lines");
    assert_eq!(
        names(&visitor, Role::Table),
        ["Service lines on EFT-8839002"]
    );
}

/// The payer denied the claim, and has paid it after all. Every line has its claim, and somebody has to look at this one.
#[tokio::test]
async fn more_than_the_claim_expects_is_an_exception_as_well() {
    let office = office().await;
    let mut visitor = office.biller(&there(&office, "CHK-550194").await).await;
    let exceptions = rows(&visitor, "Exception queue");
    let [exception] = exceptions.as_slice() else {
        panic!("{exceptions:?}");
    };
    assert_eq!(exception[0], "CLM-24062");
    assert!(exception[8].contains("Overpaid"), "{exception:?}");
    assert_eq!(amounts(&exception[8]), [2_000]);
    visitor.sees("2 of 3 lines");
    // The list says the same as the page beside it.
    visitor.tick(ONLY);
    visitor.press("Filter the list").await;
    visitor.find(Role::Heading.named("Remittance CHK-550194"));
}

/// The number in the list was counted when the lines were read, and nobody has read those of the demo practice.
#[tokio::test]
async fn the_demo_practice_counts_what_the_lines_of_its_remittances_say() {
    let office = office().await;
    let biller = office.demo.signed_in_as("biller");
    let mut counted = Vec::new();
    for one in office.every::<Remittance>().await {
        let lines = biller.get(&path::remittance_lines(one.id)).await;
        let lines: Page<RemittanceLineAnswer> = lines.json().unwrap();
        let exceptions = lines.iter().filter(|line| line.is_exception()).count();
        let exceptions = i32::try_from(exceptions).unwrap();
        assert_eq!(one.exception_count, exceptions, "{one:?}");
        counted.push(exceptions);
    }
    counted.sort_unstable();
    assert!(counted.ends_with(&[0, 1, 3]), "{counted:?}");
}

/// What a claim expects is told to those who may read claims. For everybody else the page does not say that all is well,
/// only because it cannot say what is wrong.
#[tokio::test]
async fn whoever_may_not_read_claims_learns_that_there_is_an_exception() {
    let office = office().await;
    let there = there(&office, "CHK-550194").await;
    let visitor = office.at("front-desk", &there).await;
    let summary = visitor.find(Role::Region.named("Posting summary"));
    summary.says("2 of 3 lines");
    summary.says("Needs a decision");
    visitor.sees("What the claims expect is not yours to see");
    visitor.does_not_see("Nothing to work");
    visitor.does_not_see("matched its claim");

    // That a line belongs to a claim is no secret, so the question names the same amount for everybody.
    for role in ["front-desk", "biller"] {
        let mut visitor = office.at(role, &there).await;
        visitor.press("Post the payment").await;
        let question = visitor.find(Role::AlertDialog);
        question.says("and $174.00 of it goes to the claims.");
        visitor.does_not_see("left out");
    }
}

#[tokio::test]
async fn the_list_leads_to_every_remittance_and_marks_the_open_one() {
    let office = office().await;
    let mut visitor = office.biller(REMITTANCE).await;
    let current = |visitor: &Visitor| {
        let links = visitor.all(Role::Link);
        let mut links = links
            .iter()
            .filter(|link| link.attribute("aria-current") == Some("true"));
        links.next().map(|link| link.text()).unwrap_or_default()
    };
    assert!(current(&visitor).contains("EFT-8841207"));
    let link = visitor
        .all(Role::Link)
        .iter()
        .map(|link| link.name())
        .find(|name| name.contains("EFT-8839002"))
        .unwrap();
    visitor.press(&link).await;
    visitor.find(Role::Heading.named("Remittance EFT-8839002"));
    assert!(current(&visitor).contains("EFT-8839002"));
    assert_eq!(visitor.address(), there(&office, "EFT-8839002").await);
}

#[tokio::test]
async fn the_list_can_have_only_those_that_need_a_person() {
    let office = office().await;
    let mut visitor = office.biller(&there(&office, "EFT-8839002").await).await;
    visitor.tick(ONLY);
    visitor.press("Filter the list").await;
    assert!(visitor.address().ends_with("only=exceptions"));
    visitor.does_not_see("EFT-8839002");
    // The one that was open has none, so the first that has some takes its place.
    visitor.find(Role::Heading.named("Remittance EFT-8841207"));
    visitor.press("Show every remittance").await;
    visitor.sees("EFT-8839002");
    visitor.press("Show only remittances with exceptions").await;
    assert!(visitor.find(ONLY).is_on());
}

#[tokio::test]
async fn the_next_one_with_exceptions_is_a_command_as_long_as_there_is_another() {
    let office = office().await;
    let next = "Open the next remittance with exceptions";
    let mut visitor = office.biller(&there(&office, "EFT-8841207").await).await;
    visitor.press(next).await;
    visitor.find(Role::Heading.named("Remittance CHK-550194"));
    visitor.press(next).await;
    visitor.find(Role::Heading.named("Remittance EFT-8841207"));

    let other = Filter::default().is("id", remittance(&office, "CHK-550194").await.id);
    let practice = office.demo.open().await.unwrap();
    let settled = json!({ "exceptionCount": 0 });
    practice
        .update::<Remittance>(&other, &settled)
        .await
        .unwrap();
    practice.commit().await.unwrap();
    visitor.reload().await;
    visitor.finds_no(next);
}

#[tokio::test]
async fn posting_asks_once_and_makes_one_payment() {
    let office = office().await;
    let here = there(&office, "EFT-8841207").await;
    let (mut visitor, mut other) = (office.biller(&here).await, office.biller(&here).await);
    visitor.sees("3 lines are not matched to a claim and are left out.");
    visitor.press(POST).await;
    let question = visitor.find(Role::AlertDialog.named("Post this remittance"));
    question.says("396.00");
    question.says("Cedar Mutual Health");
    // 142.00 and 131.00 are on the two lines that matched.
    question.says("273.00");
    other.press(POST).await;
    visitor.choose("Paid by", "Paper check");
    visitor.press(Role::Button.named(POST)).await;
    visitor.sees("Remittance posted");
    visitor.sees("273.00");
    visitor.sees("3 lines were left out.");
    visitor.sees("Paper check");
    visitor.finds_no(POST);

    other.press(Role::Button.named(POST)).await;
    assert_eq!(other.status(), 422);
    other.finds_no(Role::AlertDialog);
    other.sees("This has been done already.");
    let one = remittance(&office, "EFT-8841207").await;
    assert_eq!(one.status, RemittanceStatus::Posted);
    let posted = Language::En.short_date(*one.posted_at.unwrap().day());
    visitor.sees(&format!("Posted {posted}"));
    let payments: Vec<Payment> = office.rows("remittanceId", one.id).await;
    let [payment] = payments.as_slice() else {
        panic!("{payments:?}");
    };
    assert_eq!(
        (payment.amount_cents, payment.method),
        (39_600, PaymentMethod::Check)
    );
    let parts: Vec<PaymentAllocation> = office.rows("paymentId", payment.id).await;
    assert_eq!(
        parts.iter().map(|part| part.amount_cents).sum::<i32>(),
        27_300
    );
}

#[tokio::test]
async fn a_remittance_is_read_before_it_is_posted() {
    let office = office().await;
    let new = json!({
        "payerId": remittance(&office, "EFT-8841207").await.payer_id,
        "checkOrEftNumber": "EFT-90210",
        "totalPaidCents": 5_000,
        "lines": [{ "sequence": 1, "paidCents": 4_000 }],
    });
    let mut visitor = office.biller(&received(&office, &new).await).await;
    visitor.finds_no(POST);
    visitor.sees("Not read yet");
    visitor.sees("1 service line");
    visitor.sees("The payer says that it paid $50.00, and the lines come to $40.00.");
    visitor.press("Read the lines").await;
    visitor.sees("Remittance read");
    visitor.sees("0 of 1 lines matched a claim.");
    visitor.finds_no("Read the lines");
    visitor.find(POST);
}

#[tokio::test]
async fn whoever_reads_the_lines_after_somebody_else_is_told() {
    let office = office().await;
    let paid = office.claim("CLM-24044").await;
    let line = json!({ "sequence": 1, "paidCents": 4_000, "claimId": paid.id, "matched": true });
    let new = json!({
        "payerId": paid.payer_id,
        "checkOrEftNumber": "EFT-90212",
        "totalPaidCents": 4_000,
        "lines": [line],
    });
    let here = received(&office, &new).await;
    let (mut visitor, mut other) = (office.biller(&here).await, office.biller(&here).await);
    visitor.press("Read the lines").await;
    visitor.sees("1 of 1 lines matched a claim.");
    other.press("Read the lines").await;
    assert_eq!(other.status(), 422);
    other.sees("This has been done already.");
    other.find(POST);
}

#[tokio::test]
async fn only_what_is_not_matched_to_a_claim_is_left_out() {
    let office = office().await;
    let paid = office.claim("CLM-24044").await;
    let new = json!({
        "payerId": paid.payer_id,
        "checkOrEftNumber": "EFT-90211",
        "totalPaidCents": 4_000,
        "lines": [
            { "sequence": 1, "paidCents": 4_000 },
            // The payer decided about it, and there is nothing to pay.
            { "sequence": 2, "paidCents": 0, "claimId": paid.id, "matched": true },
            // It refused this one. Somebody has to work on that, and it belongs to a claim all the same.
            { "sequence": 3, "chargedCents": 12_800, "allowedCents": 0, "paidCents": 0, "claimId": paid.id, "matched": true },
        ],
    });
    let mut visitor = office.biller(&received(&office, &new).await).await;
    visitor.press("Read the lines").await;
    let ledger = rows(&visitor, "Service lines on EFT-90211");
    assert_eq!(ledger[0][1], "Not recorded");
    assert!(ledger[1][1].contains("Patientsson"), "{:?}", ledger[1]);
    assert_eq!(rows(&visitor, "Exception queue").len(), 2);

    visitor.sees("1 line is not matched to a claim and is left out.");
    visitor.press(POST).await;
    visitor.press(Role::Button.named(POST)).await;
    visitor.sees("Remittance posted");
    visitor.sees("1 line was left out.");
}

#[tokio::test]
async fn one_that_nobody_has_posted_stays_in_the_list_however_many_come_after_it() {
    let office = office().await;
    let biller = office.demo.signed_in_as("biller");
    let payer = remittance(&office, "EFT-8841207").await.payer_id;
    let visitor = office.biller(REMITTANCE).await;
    visitor.sees("CHK-550194");
    visitor.does_not_see("These are the latest");
    for number in 0..100 {
        let new = json!({
            "payerId": payer,
            "checkOrEftNumber": format!("NEW-{number}"),
            "totalPaidCents": 100,
            "receivedAt": "2026-08-12T09:00:00.000Z",
        });
        assert_eq!(biller.post(path::REMITTANCES, &new).await.status, 201);
    }

    let visitor = office.biller(REMITTANCE).await;
    visitor.sees("NEW-99");
    visitor.sees("These are the latest 100, and older ones that are not posted yet.");
    let every = office.every::<Remittance>().await;
    let old = every.iter().filter(|one| one.total_paid_cents != 100);
    for one in old {
        let number = one.check_or_eft_number.as_deref().unwrap();
        let is_listed = visitor.text().contains(number);
        assert_eq!(
            is_listed,
            one.status != RemittanceStatus::Posted,
            "{number}"
        );
    }
}

#[tokio::test]
async fn a_payment_for_hundreds_of_patients_names_all_of_them() {
    let (api, mut visitor) = stand_in().await;
    let id = |number: u32| format!("00000000-0000-4000-8000-{number:012}");
    let one = json!({
        "id": id(1), "payerId": id(2), "status": "PARSED", "totalPaidCents": 0, "exceptionCount": 0,
        "receivedAt": "2026-08-12T09:00:00.000Z", "createdAt": "2026-08-12T09:00:00.000Z",
        "updatedAt": "2026-08-12T09:00:00.000Z",
    });
    let line = |number: u32| {
        json!({
            "id": id(1_000 + number), "remittanceId": id(1), "sequence": number, "claimId": id(3),
            "patientId": id(2_000 + number), "chargedCents": 0, "allowedCents": 0, "paidCents": 0,
            "patientResponsibilityCents": 0, "remarkCodes": [], "matched": true,
            "createdAt": "2026-08-12T09:00:00.000Z", "updatedAt": "2026-08-12T09:00:00.000Z",
        })
    };
    let lines: Vec<_> = (1..=101).map(line).collect();
    let page = |rows: Vec<Value>| {
        let total = rows.len();
        let page = json!({ "page": 1, "pageSize": 100, "total": total, "totalPages": 1 });
        json!({ "data": rows, "page": page })
    };
    api.answers("GET", path::REMITTANCES, &page(vec![one]));
    api.answers("GET", &path::remittance_lines(id(1)), &page(lines));
    visitor.open(REMITTANCE).await;
    let patients = openrunic_api_patients::path::PATIENTS;
    let asked: Vec<_> = api
        .asked()
        .into_iter()
        .filter(|asked| asked.address.starts_with(patients))
        .collect();
    for number in 1..=101 {
        let id = id(2_000 + number);
        assert!(
            asked.iter().any(|asked| asked.address.contains(&id)),
            "{id}"
        );
    }
}

#[tokio::test]
async fn a_posting_without_an_answer_is_not_said_to_have_failed() {
    let office = office().await;
    let one = remittance(&office, "CHK-550194").await;
    let mut visitor = office.biller(&there(&office, "CHK-550194").await).await;
    visitor.press(POST).await;
    office.api.is_silent("POST", &path::post_remittance(one.id));
    visitor.press(Role::Button.named(POST)).await;
    visitor.sees("It is not certain whether this was saved.");
    visitor.does_not_see("Remittance posted");
}

#[tokio::test]
async fn a_remittance_that_nobody_knows_has_no_page() {
    let office = office().await;
    let unknown = "00000000-0000-4000-8000-000000000001";
    let visitor = office
        .biller(&format!("{REMITTANCE}?advice={unknown}"))
        .await;
    assert_eq!(visitor.status(), 404);
}

#[tokio::test]
async fn before_anything_has_come_the_page_leads_to_the_claims() {
    let (api, mut visitor) = stand_in().await;
    api.answers("GET", path::REMITTANCES, &nothing());
    visitor.open(REMITTANCE).await;
    visitor.find(Role::Heading.named("No remittance advice received"));
    let link = visitor.find(Role::Link.named("Go to the claim workbench"));
    assert_eq!(link.attribute("href"), Some("/billing/claims"));
    visitor.open(&format!("{REMITTANCE}?only=exceptions")).await;
    visitor.sees("No remittance on this list has exceptions.");
}

#[tokio::test]
async fn a_list_that_did_not_come_says_so() {
    let (api, mut visitor) = stand_in().await;
    api.says("GET", path::REMITTANCES, 500, &json!({}));
    visitor.open(REMITTANCE).await;
    visitor
        .find(Role::Alert)
        .says("The server could not answer");
    visitor.find(Role::Alert).says("remittances");
    visitor.finds_no(POST);
    api.answers("GET", path::REMITTANCES, &nothing());
    visitor.press("Try again").await;
    visitor.find(Role::Heading.named("No remittance advice received"));
}
