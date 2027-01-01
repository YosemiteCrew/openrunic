//! What payers say they paid, and the payments that are made of it.

use std::collections::BTreeSet;

use openrunic_api_claims::{
    claims::{ClaimAnswer, ClaimLineAnswer},
    path,
    remittances::{ParsedRemittance, PostedRemittance, RemittanceAnswer, RemittanceLineAnswer},
};
use openrunic_api_core::{Actor, AdjustmentGroup, Page, Principal};
use openrunic_database::tables::financial::{
    ClaimLine, ClaimStatus, Payment, PaymentAllocation, PaymentMethod, PaymentSource,
    PaymentStatus, Remittance, RemittanceLine, RemittanceStatus,
};
use openrunic_schema::Instant;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Office, changes_only, just, listed, refused, says, told, with, wrong};

/// Everything there is to say about a remittance besides who paid and how far it is.
fn everything() -> Value {
    json!({
        "checkOrEftNumber": "EFT-4711",
        "totalPaidCents": 9_999,
        "paidAt": "2026-08-10T00:00:00.000Z",
        "rawStorageKey": "remits/1.835",
        "parsed": { "segments": 3 },
    })
}

/// A line that pays this much for a claim.
fn paying(claim: Uuid, sequence: i32, cents: i32) -> Value {
    json!({ "claimId": claim, "sequence": sequence, "paidCents": cents, "matched": true })
}

/// What was made of a remittance.
async fn made_of(office: &Office, remittance: Uuid) -> (Vec<Payment>, Vec<PaymentAllocation>) {
    let payments: Vec<Payment> = office.rows("remittanceId", remittance).await;
    let mut parts = Vec::new();
    for payment in &payments {
        parts.extend(
            office
                .rows::<PaymentAllocation>("paymentId", payment.id)
                .await,
        );
    }
    (payments, parts)
}

/// How many payments there are and how many parts of payments.
async fn count(office: &Office) -> (usize, usize) {
    (
        office.every::<Payment>().await.len(),
        office.every::<PaymentAllocation>().await.len(),
    )
}

#[tokio::test]
async fn a_remittance_gets_the_usual_where_nothing_is_said() {
    let office = Office::open().await;
    let before = Instant::now();
    let answer = office
        .biller()
        .post(path::REMITTANCES, &json!({ "payerId": office.payer }))
        .await;
    let recorded: RemittanceAnswer = told(&answer, 201);
    assert_eq!(answer.header("location"), path::remittance(recorded.id));
    assert!(
        (before..=Instant::now()).contains(&recorded.received_at),
        "{answer}"
    );
    let expected = RemittanceAnswer {
        id: recorded.id,
        payer_id: office.payer,
        status: RemittanceStatus::Received,
        check_or_eft_number: None,
        total_paid_cents: 0,
        received_at: recorded.received_at,
        paid_at: None,
        raw_storage_key: None,
        parsed: None,
        exception_count: 0,
        posted_at: None,
        posted_by_id: None,
        created_at: recorded.created_at,
        updated_at: recorded.updated_at,
    };
    assert_eq!(recorded, expected);
    let read = office.biller().get(&path::remittance(recorded.id)).await;
    assert_eq!(told::<RemittanceAnswer>(&read, 200), recorded);
}

#[tokio::test]
async fn a_remittance_pays_what_its_lines_add_up_to() {
    let office = Office::open().await;
    let biller = office.biller();
    let claim = office.claim_in(ClaimStatus::Submitted).await.id;
    let line = json!({
        "claimId": claim,
        "sequence": 1,
        "payerControlNumber": "PCN-1",
        "code": "DEMO-VISIT-3",
        "chargedCents": 15_700,
        "allowedCents": 13_000,
        "paidCents": 12_500,
        "patientResponsibilityCents": 500,
        "adjustmentGroupCode": "CO",
        "adjustmentReasonCode": "45",
        "remarkCodes": ["N130"],
        "serviceDateFrom": "2026-08-01",
        "matched": true,
    });
    // The second one says nothing about money, and that is nothing.
    let lines = json!([line, { "sequence": 2 }]);
    let new = json!({ "payerId": office.payer, "lines": lines });
    let recorded: RemittanceAnswer = told(&biller.post(path::REMITTANCES, &new).await, 201);
    assert_eq!(recorded.total_paid_cents, 12_500);

    let answer = biller.get(&path::remittance_lines(recorded.id)).await;
    let page: Page<RemittanceLineAnswer> = told(&answer, 200);
    assert_eq!((page.page.page, page.page.page_size), (1, 5_000));
    assert_eq!((page.page.total, page.page.total_pages), (2, 1));
    let said: Value = told(&answer, 200);
    for (name, value) in line.as_object().unwrap() {
        assert_eq!(&said["data"][0][name], value, "{name} in {answer}");
    }
    let second = &page.data[1];
    let expected = RemittanceLineAnswer {
        id: second.id,
        remittance_id: recorded.id,
        claim_id: None,
        claim_line_id: None,
        patient_id: None,
        claim_number: None,
        expected_cents: None,
        sequence: 2,
        payer_control_number: None,
        code: None,
        charged_cents: 0,
        allowed_cents: 0,
        paid_cents: 0,
        patient_responsibility_cents: 0,
        adjustment_group_code: None,
        adjustment_reason_code: None,
        remark_codes: Vec::new(),
        service_date_from: None,
        matched: false,
        created_at: second.created_at,
        updated_at: second.updated_at,
    };
    assert_eq!(second, &expected);
}

/// Whoever types a remittance in from paper often finds no such amount. A service that is left to the patient altogether
/// would look like one that the payer has refused, and one that was paid for would match whatever was paid.
#[tokio::test]
async fn a_line_without_what_the_payer_allows_gets_what_is_left_to_the_patient_when_nothing_was_paid()
 {
    let office = Office::open().await;
    let biller = office.biller();
    let claim = office.claim_in(ClaimStatus::Submitted).await.id;
    for (amounts, allowed, is_refused, variance) in [
        (
            json!({ "patientResponsibilityCents": 12_500 }),
            12_500,
            false,
            Some(0),
        ),
        (
            json!({ "paidCents": 0, "patientResponsibilityCents": 12_500 }),
            12_500,
            false,
            Some(0),
        ),
        // Nobody can tell whether that is as much as it should be.
        (json!({ "paidCents": 1_250 }), 0, false, None),
        (
            json!({ "paidCents": 9_000, "patientResponsibilityCents": 1_000 }),
            0,
            false,
            None,
        ),
        // One line takes back what another had paid.
        (
            json!({ "paidCents": -9_000, "patientResponsibilityCents": -1_000 }),
            0,
            false,
            None,
        ),
        // What the payer says counts, and so does it when it says that it allows nothing.
        (
            json!({ "allowedCents": 8_000, "patientResponsibilityCents": 500 }),
            8_000,
            false,
            Some(-7_500),
        ),
        (
            json!({ "allowedCents": 0, "paidCents": 0, "patientResponsibilityCents": 500 }),
            0,
            true,
            None,
        ),
        (json!({}), 0, true, None),
    ] {
        let line = json!({ "claimId": claim, "sequence": 1, "code": "DEMO-VISIT-3", "chargedCents": 12_500 });
        let new = json!({ "payerId": office.payer, "lines": [with(line, amounts.clone())] });
        let recorded: RemittanceAnswer = told(&biller.post(path::REMITTANCES, &new).await, 201);
        let answer = biller.get(&path::remittance_lines(recorded.id)).await;
        let page: Page<RemittanceLineAnswer> = told(&answer, 200);
        let line = &page.data[0];
        assert_eq!(
            (line.allowed_cents, line.is_refused(), line.variance()),
            (allowed, is_refused, variance),
            "{amounts}"
        );
    }
}

#[tokio::test]
async fn a_line_says_whose_claim_it_is_and_what_the_claim_expects() {
    let office = Office::open().await;
    let biller = office.biller();
    let billed = |sequence: i32, code: &str, decided: Value| {
        let code = json!({ "code": code });
        with(with(office.new_line(sequence, 10_000), code), decided)
    };
    let new = json!({
        "controlNumbers": { "patientControlNumber": "CLM-24045" },
        "lines": [
            billed(1, "DEMO-VISIT-3", json!({ "allowedCents": 9_000, "paidCents": 7_500 })),
            billed(2, "DEMO-LAB-1", json!({ "allowedCents": 0, "paidCents": 0 })),
            billed(3, "DEMO-LAB-2", json!({})),
            billed(4, "DEMO-LAB-3", json!({ "allowedCents": 800, "paidCents": 800 })),
            billed(5, "DEMO-LAB-3", json!({ "allowedCents": 700, "paidCents": 700 })),
        ],
    });
    let claim = biller
        .post(path::CLAIMS, &with(office.new_claim(), new))
        .await;
    let claim: ClaimAnswer = told(&claim, 201);
    let answer = biller.get(&path::claim_lines(claim.id)).await;
    let on_claim: Page<ClaimLineAnswer> = told(&answer, 200);
    let last = on_claim.data[4].id;

    let line = |fields: Value| with(json!({ "claimId": claim.id }), fields);
    let lines = json!([
        line(json!({ "sequence": 1, "code": "DEMO-VISIT-3" })),
        line(json!({ "sequence": 2, "code": "DEMO-LAB-1" })),
        // The payer has not decided about this one as far as the claim knows.
        line(json!({ "sequence": 3, "code": "DEMO-LAB-2" })),
        // There are two of these on the claim. Only the second line here says which one it means.
        line(json!({ "sequence": 4, "code": "DEMO-LAB-3" })),
        line(json!({ "sequence": 5, "code": "DEMO-LAB-3", "claimLineId": last })),
        line(json!({ "sequence": 6 })),
        json!({ "sequence": 7, "code": "DEMO-VISIT-3" }),
    ]);
    let new = json!({ "payerId": office.payer, "lines": lines });
    let recorded: RemittanceAnswer = told(&biller.post(path::REMITTANCES, &new).await, 201);
    let answer = biller.get(&path::remittance_lines(recorded.id)).await;
    let page: Page<RemittanceLineAnswer> = told(&answer, 200);
    let expected: Vec<_> = page.iter().map(|line| line.expected_cents).collect();
    let (paid, nothing, unknown) = (Some(7_500), Some(0), None);
    assert_eq!(
        expected,
        [paid, nothing, unknown, unknown, Some(700), unknown, unknown]
    );
    let (named, alone) = page.data.split_at(6);
    for line in named {
        assert_eq!(line.patient_id, Some(claim.patient_id));
        assert_eq!(line.claim_number.as_deref(), Some("CLM-24045"));
    }
    assert_eq!((alone[0].patient_id, &alone[0].claim_number), (None, &None));
}

/// What the last request is said to have shown.
async fn shown(office: &Office) -> Vec<String> {
    let trail = office.demo.trail().await.unwrap();
    let last = trail.iter().rfind(|entry| entry.action == "phi.read");
    let targets = last.unwrap().metadata.clone().unwrap()["targets"].take();
    let kinds = targets.as_array().unwrap().iter();
    let kinds: BTreeSet<_> = kinds.map(|one| one["type"].as_str().unwrap()).collect();
    kinds.into_iter().map(str::to_owned).collect()
}

#[tokio::test]
async fn whoever_may_not_read_claims_is_told_nothing_that_is_only_on_a_claim() {
    let office = Office::open().await;
    let biller = office.biller();
    let decided = json!({ "allowedCents": 9_000, "paidCents": 7_500 });
    let new = json!({
        "controlNumbers": { "patientControlNumber": "CLM-24045" },
        "lines": [with(office.new_line(1, 10_000), decided)],
    });
    let answer = biller
        .post(path::CLAIMS, &with(office.new_claim(), new))
        .await;
    let claim: ClaimAnswer = told(&answer, 201);
    let line = json!({ "code": "DEMO-VISIT-3", "allowedCents": 9_000 });
    let new = json!({
        "payerId": office.payer,
        "lines": [with(paying(claim.id, 1, 4_000), line)],
    });
    let recorded: RemittanceAnswer = told(&biller.post(path::REMITTANCES, &new).await, 201);

    let address = path::remittance_lines(recorded.id);
    let whole: Page<RemittanceLineAnswer> = told(&biller.get(&address).await, 200);
    assert_eq!(
        shown(&office).await,
        ["Claim", "ClaimLine", "Remittance", "RemittanceLine"]
    );
    let desk = office.demo.signed_in_as("front-desk");
    refused(&desk.get(&path::claim(claim.id)).await, 403);
    let at_the_desk: Page<RemittanceLineAnswer> = told(&desk.get(&address).await, 200);
    // The claim was only looked at, to find out whose account it is.
    assert_eq!(shown(&office).await, ["Remittance", "RemittanceLine"]);

    let line = whole.data[0].clone();
    assert_eq!(line.patient_id, Some(office.patient));
    assert_eq!(line.claim_number.as_deref(), Some("CLM-24045"));
    assert_eq!(line.expected_cents, Some(7_500));
    let without = RemittanceLineAnswer {
        patient_id: None,
        claim_number: None,
        expected_cents: None,
        ..line
    };
    assert_eq!(at_the_desk.data, [without]);
}

#[tokio::test]
async fn everything_that_is_said_about_a_remittance_is_kept() {
    let office = Office::open().await;
    let biller = office.biller();
    let new = json!({
        "payerId": office.other_payer,
        "status": "EXCEPTIONS",
        "receivedAt": "2026-08-11T09:00:00.000Z",
        "lines": [{ "sequence": 0, "paidCents": 5_000 }],
    });
    let mut kept = with(new.clone(), everything());
    let recorded = biller.post(path::REMITTANCES, &kept).await;
    kept.as_object_mut().unwrap().remove("lines");
    says(&recorded, 201, &kept);

    let remittance = office
        .remittance_in(RemittanceStatus::Received, Vec::new())
        .await;
    let changed = biller
        .patch(&path::remittance(remittance.id), &everything())
        .await;
    says(
        &changed,
        200,
        &with(everything(), json!({ "status": "RECEIVED" })),
    );
}

#[tokio::test]
async fn a_remittance_stays_as_it_is_where_a_change_says_nothing() {
    let office = Office::open().await;
    let remittance = office
        .remittance_in(RemittanceStatus::Received, Vec::new())
        .await;
    let address = path::remittance(remittance.id);
    changes_only(&office.biller(), &address, json!({ "totalPaidCents": 5 })).await;
    changes_only(
        &office.biller(),
        &address,
        json!({ "checkOrEftNumber": "EFT-2" }),
    )
    .await;
}

#[tokio::test]
async fn who_paid_and_how_far_it_is_are_no_part_of_a_change() {
    let office = Office::open().await;
    let remittance = office
        .remittance_in(RemittanceStatus::Received, Vec::new())
        .await;
    for change in [
        json!({ "status": "POSTED" }),
        json!({ "payerId": office.payer }),
        json!({ "receivedAt": "2026-08-11T09:00:00Z" }),
        json!({ "exceptionCount": 0 }),
        json!({ "lines": [] }),
    ] {
        let answer = office
            .biller()
            .patch(&path::remittance(remittance.id), &change)
            .await;
        let [issue] = &wrong(&answer)[..] else {
            panic!("{answer}")
        };
        assert!(issue.contains("Unrecognized key"), "{issue}");
    }
    assert_eq!(office.row::<Remittance>(remittance.id).await, remittance);
}

#[tokio::test]
async fn a_remittance_that_contradicts_itself_is_not_recorded() {
    let office = Office::open().await;
    let recorded = async |lines: Value| {
        let new = json!({ "payerId": office.payer, "lines": lines });
        office.biller().post(path::REMITTANCES, &new).await
    };
    let twice = recorded(json!([{ "sequence": 1 }, { "sequence": 1 }])).await;
    assert_eq!(
        wrong(&twice),
        ["lines: remittance line sequences must be unique"]
    );
    let cents = |sequence: i32, cents: i64| json!({ "sequence": sequence, "paidCents": cents });
    let too_much = recorded(json!([cents(1, i32::MAX.into()), cents(2, 1)])).await;
    assert_eq!(
        wrong(&too_much),
        ["lines: the lines pay more than one payment can hold"]
    );
    for line in [
        cents(1, i64::from(i32::MIN)),
        cents(1, i64::from(i32::MAX) + 1),
        cents(-1, 1),
        json!({ "sequence": 1, "adjustmentGroupCode": "ZZ" }),
    ] {
        let answer = recorded(json!([line])).await;
        let [issue] = &wrong(&answer)[..] else {
            panic!("{answer}")
        };
        assert!(issue.starts_with("lines.0."), "{issue}");
    }
    let lines: Vec<_> = (0..5_001)
        .map(|sequence| json!({ "sequence": sequence }))
        .collect();
    let answer = recorded(json!(lines)).await;
    let [issue] = &wrong(&answer)[..] else {
        panic!("{answer}")
    };
    assert!(issue.starts_with("lines: "), "{issue}");
}

#[tokio::test]
async fn remittances_are_found_by_payer_state_and_moment() {
    let office = Office::open().await;
    let biller = office.biller();
    let another = async |status: &str, received: &str, cents: i32| {
        let row = json!({
            "payerId": office.other_payer,
            "status": status,
            "receivedAt": received,
            "totalPaidCents": cents,
        });
        office.demo.insert::<Remittance>(&row).await.unwrap().id
    };
    let second = another("PARSED", "2025-03-02T00:00:00.000Z", 300).await;
    let first = another("RECEIVED", "2025-03-01T00:00:00.000Z", 200).await;
    let third = another("EXCEPTIONS", "2025-03-03T00:00:00.000Z", 100).await;
    let theirs = async |more: &str| {
        let address = format!("{}?payerId={}{more}", path::REMITTANCES, office.other_payer);
        listed(&biller.get(&address).await)
    };
    assert_eq!(theirs("").await, [first, second, third]);
    assert_eq!(theirs("&order=desc").await, [third, second, first]);
    assert_eq!(theirs("&sort=totalPaidCents").await, [third, first, second]);
    assert_eq!(theirs("&sort=createdAt").await, [second, first, third]);
    assert_eq!(theirs("&status=PARSED").await, [second]);
    let period = "&from=2025-03-01T00:00:00Z&to=2025-03-03T00:00:00Z";
    assert_eq!(theirs(period).await, [first, second]);
}

#[tokio::test]
async fn the_lines_of_a_remittance_come_in_the_order_the_payer_sent_them() {
    let office = Office::open().await;
    let lines = vec![
        json!({ "sequence": 2 }),
        json!({ "sequence": 0 }),
        json!({ "sequence": 1, "adjustmentGroupCode": "??" }),
    ];
    let remittance = office
        .remittance_in(RemittanceStatus::Received, lines)
        .await;
    let answer = office
        .biller()
        .get(&path::remittance_lines(remittance.id))
        .await;
    let page: Page<RemittanceLineAnswer> = told(&answer, 200);
    let places: Vec<_> = page.data.iter().map(|line| line.sequence).collect();
    assert_eq!(places, [0, 1, 2]);
    // A code that nobody knows is no reason to keep the line back.
    assert_eq!(page.data[1].adjustment_group_code, None);
}

#[tokio::test]
async fn parsing_counts_the_lines_that_still_need_a_claim() {
    let office = Office::open().await;
    let claim = office.claim_in(ClaimStatus::Submitted).await.id;
    for before in [RemittanceStatus::Received, RemittanceStatus::Exceptions] {
        let lines = vec![
            paying(claim, 1, 5_000),
            json!({ "sequence": 2 }),
            json!({ "sequence": 3 }),
        ];
        let remittance = office.remittance_in(before, lines).await;
        let address = path::parse_remittance(remittance.id);
        let answer = just(&office.biller(), &address).await;
        let parsed: ParsedRemittance = told(&answer, 200);
        assert_eq!(
            (
                parsed.line_count,
                parsed.matched_count,
                parsed.exception_count
            ),
            (3, 1, 2)
        );
        let expected = RemittanceAnswer {
            status: RemittanceStatus::Parsed,
            exception_count: 2,
            updated_at: parsed.remittance.updated_at,
            ..remittance.into()
        };
        assert_eq!(parsed.remittance, expected);

        let again = office.biller().post(&address, &json!({})).await;
        assert_eq!(
            refused(&again, 409).detail,
            "A remittance in PARSED cannot move to PARSED. It can move to: POSTED."
        );
    }
    assert_eq!(count(&office).await, (4, 8));
}

/// What the payer has refused or paid too little for would be settled by nobody if only the lines without a claim counted.
#[tokio::test]
async fn parsing_counts_what_was_refused_or_paid_in_another_way_than_expected() {
    let office = Office::open().await;
    let biller = office.biller();
    let billed = |sequence: i32, code: &str, decided: Value| {
        let code = json!({ "code": code });
        with(with(office.new_line(sequence, 12_800), code), decided)
    };
    let decided = |allowed: i32, paid: i32| json!({ "allowedCents": allowed, "paidCents": paid });
    let new = json!({
        "lines": [
            billed(1, "DEMO-VISIT-3", decided(11_600, 7_800)),
            billed(2, "DEMO-LAB-1", decided(0, 0)),
            billed(3, "DEMO-LAB-2", json!({})),
        ],
    });
    let claim = biller
        .post(path::CLAIMS, &with(office.new_claim(), new))
        .await;
    let claim: ClaimAnswer = told(&claim, 201);
    let matched = |code: &str, [charged, allowed, paid, left]: [i32; 4]| {
        json!({
            "claimId": claim.id, "matched": true, "code": code, "chargedCents": charged, "allowedCents": allowed,
            "paidCents": paid, "patientResponsibilityCents": left,
        })
    };
    let (known, denied, undecided) = ("DEMO-VISIT-3", "DEMO-LAB-1", "DEMO-LAB-2");
    for (line, is_exception) in [
        // The claim says what to expect: 78.00 for one of them, and nothing for the other.
        (matched(known, [12_800, 11_600, 7_800, 3_800]), false),
        (matched(known, [12_800, 11_600, 7_700, 3_900]), true),
        (matched(known, [12_800, 11_600, 7_900, 3_700]), true),
        (matched(denied, [12_800, 0, 0, 0]), true),
        (matched(denied, [12_800, 2_000, 2_000, 0]), true),
        // It does not, so what the payer allows is compared with what it pays and with what it leaves to the patient.
        (matched(undecided, [12_800, 9_000, 7_500, 1_500]), false),
        (matched(undecided, [12_800, 9_000, 0, 9_000]), false),
        (matched(undecided, [12_800, 9_000, 7_000, 1_500]), true),
        (matched(undecided, [12_800, 0, 0, 0]), true),
        // Nothing was asked for, so nothing was refused.
        (matched(undecided, [0, 0, 0, 0]), false),
        // It is right to the cent, and nobody knows for whom it is.
        (
            json!({ "chargedCents": 100, "allowedCents": 100, "paidCents": 100 }),
            true,
        ),
    ] {
        let line = with(line, json!({ "sequence": 1 }));
        let received = RemittanceStatus::Received;
        let remittance = office.remittance_in(received, vec![line.clone()]).await;
        let answer = just(&biller, &path::parse_remittance(remittance.id)).await;
        let parsed: ParsedRemittance = told(&answer, 200);
        let expected = usize::from(is_exception);
        assert_eq!(parsed.exception_count, expected, "{line}");
        assert_eq!(parsed.remittance.exception_count, i32::from(is_exception));
        let matched = usize::from(line["matched"] == true);
        assert_eq!((parsed.line_count, parsed.matched_count), (1, matched));
        // Whoever reads the lines comes to the same.
        let lines = biller.get(&path::remittance_lines(remittance.id)).await;
        let lines: Page<RemittanceLineAnswer> = told(&lines, 200);
        assert_eq!(lines[0].is_exception(), is_exception, "{line}");
    }
}

/// The payer takes back what it had paid for one claim and pays for another, both in one payment. Its file has the first one
/// with everything below nothing, and used to be refused for it.
#[tokio::test]
async fn a_payer_can_take_back_what_it_has_paid() {
    let office = Office::open().await;
    let biller = office.biller();
    let (back, paid) = (
        office.claim_in(ClaimStatus::Paid).await,
        office.claim_in(ClaimStatus::Submitted).await,
    );
    let line = |sequence: i32, claim: Uuid, cents: i32| {
        json!({
            "sequence": sequence, "claimId": claim, "matched": true, "chargedCents": cents, "allowedCents": cents,
            "paidCents": cents, "patientResponsibilityCents": cents.min(0),
        })
    };
    let of = |lines: Vec<Value>| json!({ "payerId": office.payer, "lines": lines });
    let post = async |new: Value| {
        let recorded: RemittanceAnswer = told(&biller.post(path::REMITTANCES, &new).await, 201);
        told::<ParsedRemittance>(
            &just(&biller, &path::parse_remittance(recorded.id)).await,
            200,
        );
        let answer = just(&biller, &path::post_remittance(recorded.id)).await;
        (recorded, told::<PostedRemittance>(&answer, 200))
    };

    let both = of(vec![line(1, back.id, -4_000), line(2, paid.id, 10_000)]);
    let (recorded, posted) = post(both).await;
    assert_eq!(recorded.total_paid_cents, 6_000);
    assert_eq!(posted.payment.amount_cents, 6_000);
    assert_eq!(
        (posted.allocation_count, posted.allocated_cents),
        (2, 6_000)
    );
    let parts: Vec<PaymentAllocation> = office.rows("claimId", back.id).await;
    assert_eq!(parts[0].amount_cents, -4_000);

    // It takes back more than it pays. No money comes, and it keeps the rest from its next payment.
    let (recorded, posted) = post(of(vec![line(1, back.id, -4_000)])).await;
    assert_eq!(recorded.total_paid_cents, 0);
    assert_eq!(posted.payment.amount_cents, 0);
    assert_eq!(posted.allocated_cents, -4_000);
}

#[tokio::test]
async fn posting_makes_one_payment_and_divides_it_over_the_claims() {
    let office = Office::open().await;
    let biller = office.biller();
    let claim = office.claim_in(ClaimStatus::Submitted).await;
    let line = office.new_line(1, 15_700);
    let line = office
        .demo
        .insert(&with(line, json!({ "claimId": claim.id })))
        .await;
    let line: ClaimLine = line.unwrap();
    let paid = json!({
        "claimLineId": line.id, "adjustmentGroupCode": "CO", "adjustmentReasonCode": "45",
    });
    let lines = vec![with(paying(claim.id, 1, 10_000), paid)];
    let remittance = office.remittance_in(RemittanceStatus::Parsed, lines).await;

    let before = Instant::now();
    let answer = just(&biller, &path::post_remittance(remittance.id)).await;
    let posted: PostedRemittance = told(&answer, 200);
    // What the claim asked for was only looked at, to find out what the money is for.
    assert_eq!(
        shown(&office).await,
        ["Claim", "Remittance", "RemittanceLine"]
    );
    let at = posted.remittance.posted_at.unwrap();
    assert!((before..=Instant::now()).contains(&at), "{answer}");
    let expected = RemittanceAnswer {
        status: RemittanceStatus::Posted,
        posted_at: Some(at),
        posted_by_id: Some(biller.user),
        updated_at: posted.remittance.updated_at,
        ..remittance.clone().into()
    };
    assert_eq!(posted.remittance, expected);
    assert_eq!(
        (posted.allocation_count, posted.allocated_cents),
        (1, 10_000)
    );
    assert_eq!(posted.skipped_line_count, 0);

    let (payments, parts) = made_of(&office, remittance.id).await;
    let [payment] = &payments[..] else {
        panic!("{payments:?}")
    };
    assert_eq!(posted.payment, payment.clone().into());
    let expected = Payment {
        patient_id: None,
        payer_id: Some(office.payer),
        remittance_id: Some(remittance.id),
        source: PaymentSource::PayerEra,
        method: PaymentMethod::Eft,
        status: PaymentStatus::Posted,
        amount_cents: 10_000,
        currency: "USD".to_owned(),
        reference: Some("EFT-90210".to_owned()),
        adapter_ref: None,
        received_at: remittance.received_at,
        posted_at: Some(at),
        posted_by_id: Some(biller.user),
        note: None,
        ..payment.clone()
    };
    assert_eq!(payment, &expected);
    let [part] = &parts[..] else {
        panic!("{parts:?}")
    };
    let expected = PaymentAllocation {
        payment_id: payment.id,
        patient_id: office.patient,
        claim_id: Some(claim.id),
        claim_line_id: Some(line.id),
        charge_item_id: None,
        amount_cents: 10_000,
        adjustment_group_code: Some("CO".to_owned()),
        adjustment_reason_code: Some("45".to_owned()),
        note: None,
        ..part.clone()
    };
    assert_eq!(part, &expected);
    // Whether the claim is paid is for whoever reads the answer of the payer to say.
    let row: openrunic_database::tables::financial::Claim = office.row(claim.id).await;
    assert_eq!(row, claim);
}

/// The claim says whose account it is. A line of another claim can be about somebody else.
#[tokio::test]
async fn what_a_payer_paid_goes_to_the_claim_when_the_line_is_of_another_one() {
    let office = Office::open().await;
    let claim = office.claim_in(ClaimStatus::Submitted).await;
    let lines = office.every::<ClaimLine>().await;
    let of_another = lines.iter().find(|line| line.claim_id != claim.id).unwrap();
    let named = json!({ "claimLineId": of_another.id });
    let lines = vec![
        with(paying(claim.id, 1, 9_000), named.clone()),
        with(paying(of_another.claim_id, 2, 1_000), named),
    ];
    let remittance = office.remittance_in(RemittanceStatus::Parsed, lines).await;
    let answer = just(&office.biller(), &path::post_remittance(remittance.id)).await;
    let posted: PostedRemittance = told(&answer, 200);
    assert_eq!(posted.allocated_cents, 10_000);
    let (_, mut parts) = made_of(&office, remittance.id).await;
    parts.sort_by_key(|part| part.amount_cents);
    let parts = parts.iter().map(|part| (part.claim_id, part.claim_line_id));
    let expected = [
        (Some(of_another.claim_id), Some(of_another.id)),
        (Some(claim.id), None),
    ];
    assert_eq!(parts.collect::<Vec<_>>(), expected);
}

#[tokio::test]
async fn a_line_that_pays_nobody_is_left_out_and_counted() {
    let office = Office::open().await;
    let one = office.claim_in(ClaimStatus::Submitted).await.id;
    let other = office.claim_in(ClaimStatus::Submitted).await.id;
    let lines = vec![
        paying(one, 1, 8_000),
        paying(other, 2, 2_500),
        // The payer paid nothing for it.
        paying(one, 3, 0),
        // Nobody has settled whose it is, although somebody has a guess.
        with(paying(one, 4, 700), json!({ "matched": false })),
        json!({ "sequence": 5, "paidCents": 300 }),
        json!({ "sequence": 6, "paidCents": 200, "matched": true }),
    ];
    let remittance = office
        .remittance_in(RemittanceStatus::Exceptions, lines)
        .await;
    let cheque = json!({ "method": "CHECK" });
    let answer = office
        .biller()
        .post(&path::post_remittance(remittance.id), &cheque)
        .await;
    let posted: PostedRemittance = told(&answer, 200);
    assert_eq!(
        (posted.allocation_count, posted.allocated_cents),
        (2, 10_500)
    );
    assert_eq!(posted.skipped_line_count, 4);
    assert_eq!(posted.payment.method, PaymentMethod::Check);
    let (_, parts) = made_of(&office, remittance.id).await;
    let parts: Vec<_> = parts
        .iter()
        .map(|part| (part.claim_id, part.amount_cents))
        .collect();
    assert_eq!(parts, [(Some(one), 8_000), (Some(other), 2_500)]);
}

#[tokio::test]
async fn a_payment_is_never_smaller_than_what_is_handed_out_of_it() {
    let office = Office::open().await;
    let claim = office.claim_in(ClaimStatus::Submitted).await.id;
    // Every one of them says that it pays 100.00.
    for (lines, amount) in [
        (vec![], 10_000),
        (vec![paying(claim, 1, 4_000)], 10_000),
        (
            vec![paying(claim, 1, 8_000), paying(claim, 2, 2_500)],
            10_500,
        ),
        // The payer takes back something it has paid before.
        (
            vec![paying(claim, 1, 12_000), paying(claim, 2, -1_000)],
            11_000,
        ),
        (vec![paying(claim, 1, -1_000)], 10_000),
    ] {
        let expected: i64 = lines
            .iter()
            .map(|line| line["paidCents"].as_i64().unwrap())
            .sum();
        let remittance = office.remittance_in(RemittanceStatus::Parsed, lines).await;
        let answer = just(&office.biller(), &path::post_remittance(remittance.id)).await;
        let posted: PostedRemittance = told(&answer, 200);
        assert_eq!(posted.payment.amount_cents, amount);
        assert_eq!(i64::from(posted.allocated_cents), expected);
        let (_, parts) = made_of(&office, remittance.id).await;
        let handed_out: i64 = parts.iter().map(|part| i64::from(part.amount_cents)).sum();
        assert_eq!(handed_out, expected);
    }
}

#[tokio::test]
async fn a_remittance_without_a_number_makes_a_payment_without_one() {
    let office = Office::open().await;
    let row = json!({
        "payerId": office.payer, "status": "PARSED", "receivedAt": "2026-08-11T09:00:00.000Z",
    });
    let remittance: Remittance = office.demo.insert(&row).await.unwrap();
    let answer = just(&office.biller(), &path::post_remittance(remittance.id)).await;
    let posted: PostedRemittance = told(&answer, 200);
    assert_eq!(
        (posted.payment.reference, posted.payment.amount_cents),
        (None, 0)
    );
}

#[tokio::test]
async fn a_remittance_is_posted_once_however_often_somebody_asks() {
    let office = Office::open().await;
    let claim = office.claim_in(ClaimStatus::Submitted).await.id;
    let remittance = office
        .remittance_in(RemittanceStatus::Parsed, vec![paying(claim, 1, 10_000)])
        .await;
    let address = path::post_remittance(remittance.id);
    let (biller, admin) = (office.biller(), office.demo.signed_in_as("admin"));
    let (one, other, third) = tokio::join!(
        just(&biller, &address),
        just(&admin, &address),
        just(&biller, &address)
    );
    let mut all = [one.status, other.status, third.status];
    all.sort_unstable();
    assert_eq!(all, [200, 409, 409], "{one}\n{other}\n{third}");
    let late = just(&biller, &address).await;
    assert_eq!(
        refused(&late, 409).detail,
        "A remittance in POSTED cannot move to POSTED. It can move to: nothing."
    );
    let (payments, parts) = made_of(&office, remittance.id).await;
    assert_eq!((payments.len(), parts.len()), (1, 1));
    let parsed = just(&biller, &path::parse_remittance(remittance.id)).await;
    assert_eq!(refused(&parsed, 409).status, 409);
}

#[tokio::test]
async fn a_remittance_nobody_has_looked_at_is_not_posted() {
    let office = Office::open().await;
    let claim = office.claim_in(ClaimStatus::Submitted).await.id;
    let lines = vec![paying(claim, 1, 10_000)];
    let remittance = office
        .remittance_in(RemittanceStatus::Received, lines)
        .await;
    let answer = just(&office.biller(), &path::post_remittance(remittance.id)).await;
    assert_eq!(
        refused(&answer, 409).detail,
        "A remittance in RECEIVED cannot move to POSTED. It can move to: PARSED."
    );
    assert_eq!(made_of(&office, remittance.id).await, (vec![], vec![]));
    assert_eq!(office.row::<Remittance>(remittance.id).await, remittance);
}

#[tokio::test]
async fn a_remittance_that_pays_more_than_a_payment_can_hold_makes_none() {
    let office = Office::open().await;
    let claim = office.claim_in(ClaimStatus::Submitted).await.id;
    let lines = vec![paying(claim, 1, i32::MAX), paying(claim, 2, 1)];
    let remittance = office.remittance_in(RemittanceStatus::Parsed, lines).await;
    let answer = just(&office.biller(), &path::post_remittance(remittance.id)).await;
    assert_eq!(
        refused(&answer, 409).detail,
        "The lines pay more than one payment can hold."
    );
    assert_eq!(made_of(&office, remittance.id).await, (vec![], vec![]));
    assert_eq!(office.row::<Remittance>(remittance.id).await, remittance);
}

#[tokio::test]
async fn what_the_payer_takes_back_makes_room_for_what_it_pays() {
    let office = Office::open().await;
    let claim = office.claim_in(ClaimStatus::Submitted).await.id;
    // After two lines it is a cent too much for one payment, and the third takes that back.
    let lines = (1..).zip([i32::MAX, 1, -1]);
    let lines = lines.map(|(place, cents)| paying(claim, place, cents));
    let remittance = office
        .remittance_in(RemittanceStatus::Parsed, lines.collect())
        .await;
    let answer = just(&office.biller(), &path::post_remittance(remittance.id)).await;
    let posted: PostedRemittance = told(&answer, 200);
    assert_eq!(
        (posted.allocation_count, posted.allocated_cents),
        (3, i32::MAX)
    );
    assert_eq!(posted.payment.amount_cents, i32::MAX);
}

/// Every sum in here was worked out by hand.
#[tokio::test]
async fn a_transfer_is_divided_to_the_cent() {
    let office = Office::open().await;
    let claims = [
        office.claim_in(ClaimStatus::Acknowledged).await.id,
        office.claim_in(ClaimStatus::Paid).await.id,
    ];
    let billed = with(office.new_line(1, 15_000), json!({ "claimId": claims[0] }));
    let _: ClaimLine = office.demo.insert(&billed).await.unwrap();
    let line = |place: i32, claim: Option<Uuid>, [asked, allowed, paid, left]: [i32; 4]| {
        json!({
            "sequence": place, "claimId": claim, "matched": claim.is_some(), "chargedCents": asked,
            "allowedCents": allowed, "paidCents": paid, "patientResponsibilityCents": left,
        })
    };
    let [one, other] = claims.map(Some);
    let lines = vec![
        // Paid as agreed, and the patient owes the other 5.00.
        line(1, one, [15_000, 13_000, 12_500, 500]),
        // Less than the payer itself allows.
        line(2, one, [10_000, 9_000, 6_000, 0]),
        // Refused.
        line(3, one, [5_000, 0, 0, 5_000]),
        // Paid too much for this one the last time.
        line(4, other, [0, 0, -3_500, 0]),
        // Nobody has found out what this is for.
        line(5, None, [4_000, 4_000, 4_000, 0]),
        // This is said to be settled, and nobody said with which claim.
        with(
            line(6, None, [2_000, 2_000, 2_000, 0]),
            json!({ "matched": true }),
        ),
    ];
    let new = json!({ "payerId": office.payer, "checkOrEftNumber": "EFT-7", "lines": [] });
    let biller = office.biller();
    let answer = biller.post(path::REMITTANCES, &new).await;
    let remittance = told::<RemittanceAnswer>(&answer, 201).id;
    // Nobody can record a line that takes money back, so they are written the way the demonstration writes them.
    for line in lines {
        let line = with(line, json!({ "remittanceId": remittance }));
        let _: RemittanceLine = office.demo.insert(&line).await.unwrap();
    }
    // 125.00 + 60.00 - 35.00 + 40.00 + 20.00
    let total = json!({ "totalPaidCents": 21_000 });
    let address = path::remittance(remittance);
    told::<RemittanceAnswer>(&biller.patch(&address, &total).await, 200);

    let answer = just(&biller, &path::parse_remittance(remittance)).await;
    let parsed: ParsedRemittance = told(&answer, 200);
    // Two have no claim, whatever one of them says. One was refused, and for one the payer paid less than it allows.
    assert_eq!((parsed.matched_count, parsed.exception_count), (4, 4));
    // What was billed is only read to count them, and then to find out what the money is for.
    assert_eq!(
        shown(&office).await,
        ["Claim", "Remittance", "RemittanceLine"]
    );
    let answer = just(&biller, &path::post_remittance(remittance)).await;
    let posted: PostedRemittance = told(&answer, 200);
    assert_eq!(
        shown(&office).await,
        ["Claim", "Remittance", "RemittanceLine"]
    );
    assert_eq!(posted.payment.amount_cents, 21_000);
    // 125.00 + 60.00 - 35.00, so 60.00 of the payment wait for whoever finds the claims of the last two lines.
    assert_eq!(posted.allocated_cents, 15_000);
    assert_eq!((posted.allocation_count, posted.skipped_line_count), (3, 3));
    let (payments, parts) = made_of(&office, remittance).await;
    assert_eq!(payments.len(), 1);
    let parts = parts.iter().map(|part| (part.claim_id, part.amount_cents));
    let parts: Vec<_> = parts.collect();
    assert_eq!(parts, [(one, 12_500), (one, 6_000), (other, -3_500)]);
}

#[tokio::test]
async fn a_program_posts_no_money_and_voids_no_charge() {
    let office = Office::open().await;
    let remittance = office
        .remittance_in(RemittanceStatus::Parsed, Vec::new())
        .await;
    let program = office.demo.signed_in(Principal {
        actor: Actor::Service,
        ..office.demo.principal("biller")
    });
    let answer = just(&program, &path::post_remittance(remittance.id)).await;
    let refusal = "This has to be done by a member of staff.";
    assert_eq!(refused(&answer, 403).detail, refusal);
    let reason = json!({ "voidReason": "No" });
    let answer = program
        .post(&path::void_charge(office.charge), &reason)
        .await;
    assert_eq!(refused(&answer, 403).detail, refusal);
    assert_eq!(made_of(&office, remittance.id).await, (vec![], vec![]));
    assert_eq!(office.row::<Remittance>(remittance.id).await, remittance);
}

#[tokio::test]
async fn every_group_of_adjustments_finds_its_way_to_the_payment() {
    let office = Office::open().await;
    let claim = office.claim_in(ClaimStatus::Submitted).await.id;
    let groups = [
        AdjustmentGroup::Co,
        AdjustmentGroup::Cr,
        AdjustmentGroup::Oa,
        AdjustmentGroup::Pi,
        AdjustmentGroup::Pr,
    ];
    let lines = (1..).zip(groups).map(|(place, group)| {
        with(
            paying(claim, place, 100),
            json!({ "adjustmentGroupCode": group }),
        )
    });
    let remittance = office
        .remittance_in(RemittanceStatus::Parsed, lines.collect())
        .await;
    let answer = just(&office.biller(), &path::post_remittance(remittance.id)).await;
    assert_eq!(
        told::<PostedRemittance>(&answer, 200).allocation_count,
        groups.len()
    );
    let (_, parts) = made_of(&office, remittance.id).await;
    let kept: Vec<_> = parts
        .iter()
        .map(|part| AdjustmentGroup::named(part.adjustment_group_code.as_deref()).unwrap())
        .collect();
    assert_eq!(kept, groups);
}
