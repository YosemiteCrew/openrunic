//! The fee sheet: what was done, what it costs, and what was taken off again.

use openrunic_api_claims::{charges::ChargeAnswer, path};
use openrunic_database::tables::financial::{ChargeItem, ChargeItemStatus};
use serde_json::{Value, json};

use crate::support::{Office, changes_only, just, listed, refused, says, told, with, wrong};

/// Everything there is to say about a charge besides whose it is and where.
fn everything(office: &Office) -> Value {
    json!({
        "code": "DEMO-VISIT-4",
        "codeSystem": "http://example.invalid/fs/demo-procedures",
        "display": "Demo office visit, longer",
        "modifiers": ["25", "59"],
        "units": 2.5,
        "unitPriceCents": 6_250,
        "totalPriceCents": 15_625,
        "diagnosisPointers": [2, 1],
        "renderingProviderId": office.provider,
        "supervisingProviderId": office.provider,
        "placeOfServiceCode": "02",
        "serviceDate": "2026-08-02",
    })
}

#[tokio::test]
async fn a_charge_gets_the_usual_where_nothing_is_said() {
    let office = Office::open().await;
    let answer = office
        .biller()
        .post(path::CHARGES, &office.new_charge())
        .await;
    let recorded: ChargeAnswer = told(&answer, 201);
    assert_eq!(answer.header("location"), path::charge(recorded.id));
    assert_eq!(recorded.status, ChargeItemStatus::Open);
    assert_eq!(recorded.code_system, "http://www.ama-assn.org/go/cpt");
    assert!((recorded.units - 1.0).abs() < f64::EPSILON);
    assert!(recorded.modifiers.is_empty());
    assert!(recorded.diagnosis_pointers.is_empty());
    assert_eq!(recorded.void_reason, None);
    assert_eq!(recorded.voided_by_id, None);

    let read = office.biller().get(&path::charge(recorded.id)).await;
    assert_eq!(told::<ChargeAnswer>(&read, 200), recorded);
}

#[tokio::test]
async fn everything_that_is_said_about_a_charge_is_kept() {
    let office = Office::open().await;
    let biller = office.biller();
    let kept = everything(&office);
    let recorded = biller
        .post(path::CHARGES, &with(office.new_charge(), kept.clone()))
        .await;
    let changed = biller.patch(&path::charge(office.charge), &kept).await;
    says(
        &recorded,
        201,
        &with(kept.clone(), json!({ "encounterId": office.visit })),
    );
    says(&changed, 200, &with(kept, json!({ "status": "BILLED" })));
}

#[tokio::test]
async fn a_charge_stays_as_it_is_where_a_change_says_nothing() {
    let office = Office::open().await;
    let charge = path::charge(office.charge);
    changes_only(
        &office.biller(),
        &charge,
        json!({ "display": "Office visit, brief" }),
    )
    .await;
    changes_only(&office.biller(), &charge, json!({ "code": "DEMO-VISIT-2" })).await;
}

#[tokio::test]
async fn the_state_of_a_charge_is_no_part_of_a_change() {
    let office = Office::open().await;
    let voided = json!({ "status": "VOIDED", "voidReason": "Entered twice." });
    let answer = office
        .biller()
        .patch(&path::charge(office.charge), &voided)
        .await;
    assert_eq!(answer.status, 422, "{answer}");
    let charge: ChargeItem = office.row(office.charge).await;
    assert_eq!(
        (charge.status, charge.void_reason),
        (ChargeItemStatus::Billed, None)
    );
}

#[tokio::test]
async fn charges_are_found_by_patient_visit_site_state_and_day() {
    let office = Office::open().await;
    let biller = office.biller();
    let another = async |fields: Value| {
        let charge = with(office.new_charge(), fields);
        office.demo.insert::<ChargeItem>(&charge).await.unwrap().id
    };
    let first = another(json!({ "serviceDate": "2025-03-01", "totalPriceCents": 300 })).await;
    let second = another(json!({ "serviceDate": "2025-03-02", "totalPriceCents": 100 })).await;
    let annex = another(json!({ "serviceDate": "2025-03-03", "totalPriceCents": 200, "facilityId": office.annex, "status": "VOIDED" })).await;
    let found =
        async |query: String| listed(&biller.get(&format!("{}?{query}", path::CHARGES)).await);
    let hers = [first, second, annex, office.charge];
    assert_eq!(found(format!("patientId={}", office.patient)).await, hers);
    assert_eq!(found(format!("encounterId={}", office.visit)).await, hers);
    assert_eq!(found(format!("facilityId={}", office.annex)).await, [annex]);
    assert_eq!(found("status=VOIDED".to_owned()).await, [annex]);

    // One day ends where the next begins.
    let days = async |more: &str| found(format!("from=2025-03-01&to=2025-03-03{more}")).await;
    assert_eq!(days("").await, [first, second]);
    assert_eq!(days("&order=desc").await, [second, first]);
    assert_eq!(days("&sort=totalPriceCents").await, [second, first]);
    assert_eq!(days("&sort=createdAt&order=desc").await, [second, first]);
    assert_eq!(
        found("from=2025-03-03&to=2025-03-04".to_owned()).await,
        [annex]
    );
}

#[tokio::test]
async fn a_charge_is_voided_with_a_reason_and_a_name() {
    let office = Office::open().await;
    let biller = office.biller();
    for status in ["OPEN", "BILLED"] {
        let charge = with(office.new_charge(), json!({ "status": status }));
        let charge: ChargeItem = office.demo.insert(&charge).await.unwrap();
        let reason = json!({ "voidReason": "Coded against the wrong visit." });
        let answer = biller.post(&path::void_charge(charge.id), &reason).await;
        let voided: ChargeAnswer = told(&answer, 200);
        let expected = ChargeAnswer {
            status: ChargeItemStatus::Voided,
            void_reason: Some("Coded against the wrong visit.".to_owned()),
            voided_by_id: Some(biller.user),
            updated_at: voided.updated_at,
            ..charge.into()
        };
        assert_eq!(voided, expected);
    }
}

#[tokio::test]
async fn a_charge_is_voided_once() {
    let office = Office::open().await;
    let address = path::void_charge(office.charge);
    let (one, other) = (
        json!({ "voidReason": "One." }),
        json!({ "voidReason": "Other." }),
    );
    let (biller, admin) = (office.biller(), office.demo.signed_in_as("admin"));
    let (one, other) = tokio::join!(biller.post(&address, &one), admin.post(&address, &other));
    let (done, late) = if one.status == 200 {
        (one, other)
    } else {
        (other, one)
    };
    let done: ChargeAnswer = told(&done, 200);
    let problem = refused(&late, 409);
    assert_eq!(
        problem.detail,
        "A charge in VOIDED cannot move to VOIDED. It can move to: nothing."
    );
    let row: ChargeItem = office.row(office.charge).await;
    assert_eq!(ChargeAnswer::from(row), done);
}

#[tokio::test]
async fn nobody_voids_a_charge_without_saying_why() {
    let office = Office::open().await;
    let address = path::void_charge(office.charge);
    let nothing = just(&office.biller(), &address).await;
    let blank = office
        .biller()
        .post(&address, &json!({ "voidReason": "" }))
        .await;
    for answer in [nothing, blank] {
        let [issue] = &wrong(&answer)[..] else {
            panic!("{answer}")
        };
        assert!(issue.starts_with("voidReason: "), "{issue}");
    }
    let new = with(office.new_charge(), json!({ "status": "VOIDED" }));
    let answer = office.biller().post(path::CHARGES, &new).await;
    assert_eq!(
        wrong(&answer),
        ["voidReason: a voided charge must record why"]
    );
    let charge: ChargeItem = office.row(office.charge).await;
    assert_eq!(charge.status, ChargeItemStatus::Billed);
}

#[tokio::test]
async fn a_charge_has_no_more_units_than_the_fee_sheet_has_room_for() {
    let office = Office::open().await;
    let biller = office.biller();
    let recorded = async |units: Value| {
        let charge = with(office.new_charge(), json!({ "units": units }));
        biller.post(path::CHARGES, &charge).await
    };
    // Three decimals are kept, and the rest is rounded.
    for (units, kept) in [
        (0.001, 0.001),
        (999_999.999, 999_999.999),
        (0.123_456_789, 0.123),
    ] {
        says(
            &recorded(json!(units)).await,
            201,
            &json!({ "units": kept }),
        );
    }
    for units in [0.0004, 1_000_000.0] {
        let answer = recorded(json!(units)).await;
        assert_eq!(
            wrong(&answer),
            ["units: expected a number from 0.001 to 999999.999"]
        );
        let change = json!({ "units": units });
        let answer = biller.patch(&path::charge(office.charge), &change).await;
        assert_eq!(
            wrong(&answer),
            ["units: expected a number from 0.001 to 999999.999"]
        );
    }
    for units in [json!(0), json!(-1), json!("2")] {
        let answer = recorded(units).await;
        let [issue] = &wrong(&answer)[..] else {
            panic!("{answer}")
        };
        assert!(issue.starts_with("units: "), "{issue}");
    }
}

#[tokio::test]
async fn a_price_is_a_whole_number_of_cents_that_the_database_can_hold() {
    let office = Office::open().await;
    let biller = office.biller();
    let most = json!({ "unitPriceCents": i32::MAX, "totalPriceCents": i32::MAX });
    says(
        &biller
            .post(path::CHARGES, &with(office.new_charge(), most.clone()))
            .await,
        201,
        &most,
    );
    for cents in [
        json!(-1),
        json!(12.5),
        json!(2_147_483_648_i64),
        json!("100"),
    ] {
        for field in ["unitPriceCents", "totalPriceCents"] {
            let charge = with(office.new_charge(), json!({ field: cents }));
            let answer = biller.post(path::CHARGES, &charge).await;
            let [issue] = &wrong(&answer)[..] else {
                panic!("{answer}")
            };
            assert!(issue.starts_with(field), "{issue}");
        }
    }
}
