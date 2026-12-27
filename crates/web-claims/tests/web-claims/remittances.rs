//! What payers say they paid, and the payment that is made of it.

use openrunic_api_claims::path;
use openrunic_app_core::testing::{Role, Visitor};
use openrunic_database::tables::financial::{
    Payment, PaymentAllocation, PaymentMethod, Remittance, RemittanceLine, RemittanceStatus,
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
    // The payer refused it. There is nothing to compare with, so it is neither matched nor underpaid.
    let (words, cents) = verdict("CLM-24061");
    assert!(
        !words.contains("Matched") && !words.contains("Underpaid"),
        "{words}"
    );
    assert!(cents.is_empty(), "{words}");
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
    let visitor = office.biller(&there(&office, "CHK-550194").await).await;
    visitor.find(Role::Heading.named("Nothing to work"));
    visitor.sees("Every line on CHK-550194 matched its claim.");
    visitor.sees("3 of 3 lines");
    assert_eq!(
        names(&visitor, Role::Table),
        ["Service lines on CHK-550194"]
    );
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
    let mut visitor = office.biller(&there(&office, "CHK-550194").await).await;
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
    let mut visitor = office.biller(&there(&office, "CHK-550194").await).await;
    visitor.press(next).await;
    visitor.find(Role::Heading.named("Remittance EFT-8841207"));
    visitor.finds_no(next);
}

#[tokio::test]
async fn posting_asks_once_and_makes_one_payment() {
    let office = office().await;
    let here = there(&office, "EFT-8841207").await;
    let (mut visitor, mut other) = (office.biller(&here).await, office.biller(&here).await);
    visitor.sees("3 lines have exceptions and are left out.");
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
async fn only_what_belongs_to_no_claim_is_left_out() {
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
        ],
    });
    let mut visitor = office.biller(&received(&office, &new).await).await;
    visitor.press("Read the lines").await;
    let ledger = rows(&visitor, "Service lines on EFT-90211");
    assert_eq!(ledger[0][1], "Not recorded");
    assert!(ledger[1][1].contains("Patientsson"), "{:?}", ledger[1]);

    visitor.sees("1 line has an exception and is left out.");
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
