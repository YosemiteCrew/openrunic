//! What holds for every route, whatever it does.

use std::collections::HashSet;

use openrunic_api_claims::{
    charges::{ChargeChange, ChargeQuery, ChargeVoid, NewCharge},
    claims::{ClaimChange, ClaimMove, ClaimOutcome, ClaimQuery, NewClaim},
    coverage::{CoverageChange, CoverageQuery, EligibilityQuestion, NewCoverage},
    path,
    payers::PayerQuery,
    remittances::{NewRemittance, RemittanceChange, RemittancePosting, RemittanceQuery},
    routes,
};
use openrunic_api_core::{
    openapi,
    testing::{Demo, query_there_and_back, there_and_back},
};
use openrunic_database::{
    Filter,
    tables::{
        clinical::Encounter,
        financial::{ChargeItem, Claim, ClaimStatus},
        registration::Coverage,
    },
};
use serde_json::{Value, json};
use uuid::{Uuid, uuid};

use crate::support::{Office, refused, with, wrong};

/// An identifier that nothing has.
const NOBODY: Uuid = uuid!("019f7285-ffff-7000-8b30-557a9fc4e90e");

#[tokio::test]
async fn nobody_gets_past_a_route_who_should_not() {
    let demo = Demo::new(routes()).await.unwrap();
    demo.check_gates().await.unwrap();
}

#[test]
fn every_route_is_published_under_a_name_of_its_own() {
    let document: Value = openapi::document(&routes()).unwrap();
    let paths = document["paths"].as_object().unwrap().values();
    let operations: Vec<_> = paths
        .flat_map(|path| path.as_object().unwrap().values())
        .filter_map(|operation| operation["operationId"].as_str())
        .collect();
    assert_eq!(operations.len(), 28);
    assert_eq!(
        operations.iter().collect::<HashSet<_>>().len(),
        28,
        "{operations:?}"
    );
}

#[test]
fn an_app_and_the_server_mean_the_same_by_everything_they_send() {
    let page = "page=2&pageSize=10&order=desc";
    let id = NOBODY;
    let query = format!("{page}&ids={id}&active=false");
    query_there_and_back::<PayerQuery>(&query).unwrap();
    let query = format!("{page}&patientId={id}&payerId={id}&rank=TERTIARY&status=DRAFT");
    query_there_and_back::<CoverageQuery>(&format!("{query}&sort=effectiveFrom")).unwrap();
    let query = format!("{page}&patientId={id}&encounterId={id}&facilityId={id}&status=VOIDED");
    let query = format!("{query}&from=2026-08-01&to=2026-08-31&unbilledOnly=true");
    query_there_and_back::<ChargeQuery>(&format!("{query}&sort=totalPriceCents")).unwrap();
    let days = "from=2026-08-01T00:00:00.000Z&to=2026-08-31T00:00:00.000Z";
    let query =
        format!("{page}&{days}&patientId={id}&payerId={id}&encounterId={id}&status=REBILLED");
    let query = format!("{query}&window=submittedAt&sort=totalChargedCents");
    query_there_and_back::<ClaimQuery>(&query).unwrap();
    let query = format!("{page}&{days}&payerId={id}&status=EXCEPTIONS&sort=totalPaidCents");
    query_there_and_back::<RemittanceQuery>(&query).unwrap();

    let details = json!({
        "rank": "SECONDARY",
        "status": "CANCELLED",
        "groupNumber": "G",
        "planName": "P",
        "subscriberRelationshipCode": "spouse",
        "subscriberGivenName": "Testar",
        "subscriberFamilyName": "Patientsson",
        "subscriberBirthDate": "1994-03-02",
        "effectiveFrom": "2026-02-01",
        "effectiveTo": "2026-11-30",
        "copayCents": 1,
        "deductibleCents": 2,
        "acceptAssignment": false,
    });
    let owner = json!({ "patientId": id, "payerId": id, "memberId": "M" });
    there_and_back::<NewCoverage>(&with(details.clone(), owner)).unwrap();
    there_and_back::<CoverageChange>(&with(details, json!({ "memberId": "M" }))).unwrap();
    there_and_back::<EligibilityQuestion>(&json!({ "serviceDate": "2026-08-01" })).unwrap();

    let change = json!({
        "code": "C",
        "codeSystem": "http://example.invalid/fs/demo-procedures",
        "display": "D",
        "modifiers": ["25"],
        "units": 1.5,
        "unitPriceCents": 1,
        "totalPriceCents": 2,
        "diagnosisPointers": [1],
        "renderingProviderId": id,
        "supervisingProviderId": id,
        "placeOfServiceCode": "11",
        "serviceDate": "2026-08-01",
    });
    let owner = json!({
        "facilityId": id, "encounterId": id, "patientId": id, "status": "VOIDED", "voidReason": "R",
    });
    there_and_back::<NewCharge>(&with(change.clone(), owner)).unwrap();
    there_and_back::<ChargeChange>(&change).unwrap();
    there_and_back::<ChargeVoid>(&json!({ "voidReason": "R" })).unwrap();

    let line = json!({
        "chargeItemId": id,
        "sequence": 1,
        "code": "C",
        "codeSystem": "http://example.invalid/fs/demo-procedures",
        "modifiers": ["25"],
        "units": 1.5,
        "chargedCents": 1,
        "allowedCents": 2,
        "paidCents": 3,
        "adjustedCents": -4,
        "diagnosisPointers": [1],
        "serviceDateFrom": "2026-08-01",
        "serviceDateTo": "2026-08-02",
        "statusReason": "R",
    });
    let shared = json!({
        "coverageId": id,
        "payerId": id,
        "frequency": "VOID",
        "diagnosisCodes": ["J06.9"],
        "totalChargedCents": 5,
        "controlNumbers": { "ST": "0001" },
        "snapshot": {},
    });
    let new = json!({
        "patientId": id,
        "encounterId": id,
        "status": "REBILLED",
        "secondaryOfId": id,
        "priorClaimId": id,
        "lines": [line],
    });
    there_and_back::<NewClaim>(&with(shared.clone(), new)).unwrap();
    let money = json!({
        "totalPaidCents": 1,
        "totalAdjustedCents": -2,
        "patientResponsibilityCents": 3,
        "statusReason": "R",
    });
    there_and_back::<ClaimChange>(&with(shared, money)).unwrap();
    let step = json!({ "statusReason": "R", "detail": { "a": [1] } });
    there_and_back::<ClaimMove>(&step).unwrap();
    for source in ["277", "835", "999", "system", "user"] {
        let at = "2026-08-01T00:00:00.000Z";
        let outcome = json!({ "status": "PARTIAL", "occurredAt": at, "source": source });
        there_and_back::<ClaimOutcome>(&with(step.clone(), outcome)).unwrap();
    }

    let line = json!({
        "claimId": id,
        "claimLineId": id,
        "sequence": 0,
        "payerControlNumber": "P",
        "code": "C",
        "chargedCents": 1,
        "allowedCents": 2,
        "paidCents": 3,
        "patientResponsibilityCents": 4,
        "adjustmentGroupCode": "PR",
        "adjustmentReasonCode": "1",
        "remarkCodes": ["N130"],
        "serviceDateFrom": "2026-08-01",
        "matched": true,
    });
    let change = json!({
        "checkOrEftNumber": "E",
        "totalPaidCents": 1,
        "paidAt": "2026-08-01T00:00:00.000Z",
        "rawStorageKey": "K",
        "parsed": {},
    });
    let new = json!({
        "payerId": id,
        "status": "PARSED",
        "receivedAt": "2026-08-01T00:00:00.000Z",
        "lines": [line],
    });
    there_and_back::<NewRemittance>(&with(change.clone(), new)).unwrap();
    there_and_back::<RemittanceChange>(&change).unwrap();
    there_and_back::<RemittancePosting>(&json!({ "method": "ACH" })).unwrap();
}

#[tokio::test]
async fn nothing_is_recorded_that_cannot_be() {
    let office = Office::open().await;
    let biller = office.biller();
    let of_line = |fields: Value| json!({ "lines": [with(office.new_line(1, 100), fields)] });
    let long = "x".repeat(1_025);
    for (address, new, fields, place) in [
        (
            path::COVERAGE,
            office.new_coverage(),
            json!({ "memberId": "" }),
            "memberId",
        ),
        (
            path::COVERAGE,
            office.new_coverage(),
            json!({ "rank": "QUATERNARY" }),
            "rank",
        ),
        (
            path::COVERAGE,
            office.new_coverage(),
            json!({ "copayCents": -500 }),
            "copayCents",
        ),
        (
            path::COVERAGE,
            office.new_coverage(),
            json!({ "deductibleCents": -1 }),
            "deductibleCents",
        ),
        (
            path::COVERAGE,
            office.new_coverage(),
            json!({ "effectiveFrom": "2026-02-30" }),
            "effectiveFrom",
        ),
        (
            path::CHARGES,
            office.new_charge(),
            json!({ "modifiers": ["25", "GT", "59", "XU", "GY"] }),
            "modifiers",
        ),
        (
            path::CHARGES,
            office.new_charge(),
            json!({ "modifiers": ["2"] }),
            "modifiers.0",
        ),
        (
            path::CHARGES,
            office.new_charge(),
            json!({ "diagnosisPointers": [0] }),
            "diagnosisPointers.0",
        ),
        (
            path::CHARGES,
            office.new_charge(),
            json!({ "diagnosisPointers": [13] }),
            "diagnosisPointers.0",
        ),
        (
            path::CHARGES,
            office.new_charge(),
            json!({ "diagnosisPointers": [1, 2, 3, 4, 5] }),
            "diagnosisPointers",
        ),
        (
            path::CHARGES,
            office.new_charge(),
            json!({ "placeOfServiceCode": "11111" }),
            "placeOfServiceCode",
        ),
        (
            path::CHARGES,
            office.new_charge(),
            json!({ "status": "PAID" }),
            "status",
        ),
        (
            path::CLAIMS,
            office.new_claim(),
            json!({ "status": "MAILED" }),
            "status",
        ),
        (
            path::CLAIMS,
            office.new_claim(),
            json!({ "diagnosisCodes": [""] }),
            "diagnosisCodes.0",
        ),
        (
            path::CLAIMS,
            office.new_claim(),
            json!({ "totalChargedCents": -1 }),
            "totalChargedCents",
        ),
        (
            path::CLAIMS,
            office.new_claim(),
            json!({ "controlNumbers": "0001" }),
            "controlNumbers",
        ),
        (
            path::CLAIMS,
            office.new_claim(),
            of_line(json!({ "sequence": 0 })),
            "lines.0.sequence",
        ),
        (
            path::CLAIMS,
            office.new_claim(),
            of_line(json!({ "sequence": 51 })),
            "lines.0.sequence",
        ),
        (
            path::CLAIMS,
            office.new_claim(),
            of_line(json!({ "chargedCents": -1 })),
            "lines.0.chargedCents",
        ),
        (
            path::CLAIMS,
            office.new_claim(),
            of_line(json!({ "units": 0 })),
            "lines.0.units",
        ),
        (
            path::REMITTANCES,
            json!({ "payerId": office.payer }),
            json!({ "totalPaidCents": -1 }),
            "totalPaidCents",
        ),
        (
            path::REMITTANCES,
            json!({ "payerId": office.payer }),
            json!({ "rawStorageKey": long }),
            "rawStorageKey",
        ),
        (
            path::REMITTANCES,
            json!({ "payerId": office.payer }),
            json!({ "status": "LOST" }),
            "status",
        ),
    ] {
        let answer = biller.post(address, &with(new, fields.clone())).await;
        let issues = refused(&answer, 422).errors;
        let places: Vec<_> = issues.iter().map(|issue| issue.path.as_str()).collect();
        assert_eq!(places, [place], "{fields}: {answer}");
    }
    // The first diagnosis is 1. What is below that is no pointer, and none to a diagnosis of the claim either.
    for pointer in [0, -1] {
        let fields = of_line(json!({ "diagnosisPointers": [pointer] }));
        let claim = with(office.new_claim(), fields);
        let answer = biller.post(path::CLAIMS, &claim).await;
        let issues = refused(&answer, 422).errors;
        let places: Vec<_> = issues.iter().map(|issue| issue.path.as_str()).collect();
        assert_eq!(places, ["lines.0.diagnosisPointers.0", "lines"], "{answer}");
    }
}

#[tokio::test]
async fn nothing_can_be_done_to_what_is_not_there() {
    let office = Office::open().await;
    let biller = office.biller();
    let lost = json!({ "status": "DENIED", "source": "user" });
    for (refusal, address, change) in [
        (
            "No such coverage record.",
            path::coverage(NOBODY),
            json!({ "planName": "P" }),
        ),
        (
            "No such charge.",
            path::charge(NOBODY),
            json!({ "display": "D" }),
        ),
        (
            "No such claim.",
            path::claim(NOBODY),
            json!({ "statusReason": "R" }),
        ),
        (
            "No such remittance.",
            path::remittance(NOBODY),
            json!({ "totalPaidCents": 1 }),
        ),
    ] {
        let answer = biller.patch(&address, &change).await;
        assert_eq!(refused(&answer, 404).detail, refusal);
        let answer = biller.patch(&address, &json!({})).await;
        assert_eq!(
            wrong(&answer),
            [": the patch must change at least one field"]
        );
    }
    for (refusal, address, body) in [
        (
            "No such coverage record.",
            path::eligibility(NOBODY),
            json!({ "serviceDate": "2026-08-01" }),
        ),
        (
            "No such charge.",
            path::void_charge(NOBODY),
            json!({ "voidReason": "R" }),
        ),
        ("No such charge.", path::restore_charge(NOBODY), json!({})),
        ("No such claim.", path::scrub_claim(NOBODY), json!({})),
        ("No such claim.", path::submit_claim(NOBODY), json!({})),
        ("No such claim.", path::claim_status(NOBODY), lost),
        (
            "No such remittance.",
            path::parse_remittance(NOBODY),
            json!({}),
        ),
        (
            "No such remittance.",
            path::post_remittance(NOBODY),
            json!({}),
        ),
    ] {
        let answer = biller.post(&address, &body).await;
        assert_eq!(refused(&answer, 404).detail, refusal);
    }
    for (refusal, address) in [
        ("No such claim.", path::claim_lines(NOBODY)),
        ("No such claim.", path::claim_history(NOBODY)),
        ("No such remittance.", path::remittance_lines(NOBODY)),
    ] {
        assert_eq!(refused(&biller.get(&address).await, 404).detail, refusal);
    }
}

#[tokio::test]
async fn whatever_a_record_names_has_to_be_there() {
    let office = Office::open().await;
    let biller = office.biller();
    let (coverage, charge, claim) = (
        office.new_coverage(),
        office.new_charge(),
        office.new_claim(),
    );
    let remittance = json!({ "payerId": office.payer });
    for (address, new) in [
        (path::COVERAGE, &coverage),
        (path::CHARGES, &charge),
        (path::CLAIMS, &claim),
    ] {
        let new = with(new.clone(), json!({ "patientId": NOBODY }));
        assert_eq!(
            refused(&biller.post(address, &new).await, 404).detail,
            "No such patient."
        );
    }
    for (address, new, field) in [
        (path::COVERAGE, &coverage, "payerId"),
        (path::CHARGES, &charge, "encounterId"),
        (path::CHARGES, &charge, "renderingProviderId"),
        (path::CLAIMS, &claim, "encounterId"),
        (path::CLAIMS, &claim, "coverageId"),
        (path::CLAIMS, &claim, "payerId"),
        (path::CLAIMS, &claim, "secondaryOfId"),
        (path::CLAIMS, &claim, "priorClaimId"),
        (path::REMITTANCES, &remittance, "payerId"),
    ] {
        let new = with(new.clone(), json!({ field: NOBODY }));
        let answer = biller.post(address, &new).await;
        assert_eq!(
            wrong(&answer),
            [format!("{field}: there is no such record")]
        );
    }
    // Of several lines it is the one that is wrong.
    let line = with(office.new_line(2, 100), json!({ "chargeItemId": NOBODY }));
    let lines = json!({ "lines": [office.new_line(1, 100), line] });
    let answer = biller.post(path::CLAIMS, &with(claim, lines)).await;
    assert_eq!(
        wrong(&answer),
        ["lines.1.chargeItemId: there is no such record"]
    );
    for field in ["claimId", "claimLineId"] {
        let lines = json!({ "lines": [{ "sequence": 1 }, { "sequence": 2, field: NOBODY }] });
        let new = with(remittance.clone(), lines);
        let answer = biller.post(path::REMITTANCES, &new).await;
        assert_eq!(
            wrong(&answer),
            [format!("lines.1.{field}: there is no such record")]
        );
    }

    let claim = office.claim_in(ClaimStatus::Draft).await.id;
    for (address, field) in [
        (path::charge(office.charge), "renderingProviderId"),
        (path::claim(claim), "coverageId"),
        (path::claim(claim), "payerId"),
    ] {
        let answer = biller.patch(&address, &json!({ field: NOBODY })).await;
        assert_eq!(
            wrong(&answer),
            [format!("{field}: there is no such record")]
        );
    }
}

/// The payer of one patient would be asked for what was done for another, and read what they were treated for.
#[tokio::test]
async fn whatever_a_record_names_is_about_the_same_patient() {
    let office = Office::open().await;
    let biller = office.biller();
    let others = Filter::default().is_none_of("patientId", [office.patient]);
    let visit = office.demo.rows::<Encounter>(&others).await.unwrap()[0].id;
    let coverage = office.demo.rows::<Coverage>(&others).await.unwrap()[0].id;
    let charge = office.demo.rows::<ChargeItem>(&others).await.unwrap()[0].id;
    let claims = office.demo.rows::<Claim>(&others).await.unwrap();
    let draft = office.claim_in(ClaimStatus::Draft).await;
    let before = office.demo.rows::<Claim>(&Filter::default()).await.unwrap();
    for (address, new, field, theirs) in [
        (path::CHARGES, office.new_charge(), "encounterId", visit),
        (path::CLAIMS, office.new_claim(), "encounterId", visit),
        (path::CLAIMS, office.new_claim(), "coverageId", coverage),
        (
            path::CLAIMS,
            office.new_claim(),
            "secondaryOfId",
            claims[0].id,
        ),
        (
            path::CLAIMS,
            office.new_claim(),
            "priorClaimId",
            claims[0].id,
        ),
    ] {
        let answer = biller
            .post(address, &with(new, json!({ field: theirs })))
            .await;
        let expected = [format!("{field}: there is no such record")];
        assert_eq!(wrong(&answer), expected, "{address}");
    }
    let line = with(office.new_line(1, 100), json!({ "chargeItemId": charge }));
    let new = with(office.new_claim(), json!({ "lines": [line] }));
    let answer = biller.post(path::CLAIMS, &new).await;
    assert_eq!(
        wrong(&answer),
        ["lines.0.chargeItemId: there is no such record"]
    );
    let change = json!({ "coverageId": coverage });
    let answer = biller.patch(&path::claim(draft.id), &change).await;
    assert_eq!(wrong(&answer), ["coverageId: there is no such record"]);
    let after = office.demo.rows::<Claim>(&Filter::default()).await.unwrap();
    assert_eq!(after, before);
}
