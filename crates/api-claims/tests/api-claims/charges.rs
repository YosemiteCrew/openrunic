//! The fee sheet: what was done, what it costs, and what was taken off again.

use openrunic_api_claims::{charges::ChargeAnswer, path};
use openrunic_api_core::testing::Answered;
use openrunic_api_payments::path::{PAYMENTS, STATEMENTS};
use openrunic_database::Filter;
use openrunic_database::tables::clinical::{Encounter, EncounterStatus};
use openrunic_database::tables::financial::{
    ChargeItem, ChargeItemStatus, Claim, ClaimLine, ClaimStatus, Statement,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Office, changes_only, just, listed, refused, says, told, with, wrong};

const ON_A_CLAIM: &str = "This visit is billed already, and the claim has a copy of its charges. Ask whoever bills it to \
    change them.";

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

/// A claim that was voided asks nobody for money, and one that was replaced leaves that to the one in its place. What is in
/// no other claim is still to be billed, whatever the charge says about itself.
#[tokio::test]
async fn what_nobody_has_billed_is_open_and_in_no_claim_that_stands() {
    use ClaimStatus::{
        Acknowledged, Denied, Draft, Paid, Partial, Rebilled, Rejected, Scrubbed, Submitted, Void,
    };
    let office = Office::open().await;
    let biller = office.biller();
    let charge = async |status: &str, claims: &[ClaimStatus]| {
        let charge = with(office.new_charge(), json!({ "status": status }));
        let charge = office.demo.insert::<ChargeItem>(&charge).await.unwrap().id;
        for status in claims {
            let claim = office.claim_in(*status).await.id;
            let line = json!({ "claimId": claim, "chargeItemId": charge });
            let line = with(office.new_line(1, 12_500), line);
            office.demo.insert::<ClaimLine>(&line).await.unwrap();
        }
        charge
    };
    let hers = format!("{}?patientId={}", path::CHARGES, office.patient);
    let found = async |more: &str| {
        let mut found: Vec<Uuid> = listed(&biller.get(&format!("{hers}{more}")).await);
        found.sort();
        found
    };
    let mut waiting = Vec::new();
    for claims in [&[][..], &[Void], &[Rebilled], &[Void, Rebilled, Void]] {
        waiting.push(charge("OPEN", claims).await);
    }
    let mut others = vec![office.charge];
    for status in [
        Draft,
        Scrubbed,
        Submitted,
        Acknowledged,
        Rejected,
        Denied,
        Paid,
        Partial,
    ] {
        others.push(charge("OPEN", &[status]).await);
    }
    others.push(charge("OPEN", &[Rebilled, Draft]).await);
    others.push(charge("VOIDED", &[]).await);
    others.push(charge("BILLED", &[]).await);
    assert_eq!(found("&unbilledOnly=true").await, waiting);
    // It is one condition among others, and `false` is as good as nothing.
    for more in ["&to=2026-08-01", "&status=BILLED"] {
        let found = found(&format!("&unbilledOnly=true{more}")).await;
        assert!(found.is_empty(), "{more}");
    }
    let mut all = [waiting, others].concat();
    all.sort();
    assert_eq!(found("&unbilledOnly=false").await, all);
}

/// Its charges stay open. Nobody owes anything for them, and a claim would ask an insurance for a visit that never was.
#[tokio::test]
async fn a_visit_that_did_not_take_place_does_not_wait_to_be_billed() {
    use EncounterStatus::{Cancelled, Completed, EnteredInError, InProgress, OnHold, Planned};
    let office = Office::open().await;
    let charge = async |status: EncounterStatus| {
        let visit = json!({
            "facilityId": office.site, "patientId": office.patient, "providerId": office.provider,
            "class": "AMBULATORY", "status": status, "startedAt": "2026-08-01T09:00:00.000Z",
        });
        let visit = office.demo.insert::<Encounter>(&visit).await.unwrap().id;
        let charge = with(office.new_charge(), json!({ "encounterId": visit }));
        office.demo.insert::<ChargeItem>(&charge).await.unwrap().id
    };
    let mut waiting = Vec::new();
    for status in [Planned, InProgress, OnHold, Completed] {
        waiting.push(charge(status).await);
    }
    for status in [Cancelled, EnteredInError] {
        charge(status).await;
    }
    let hers = format!("{}?patientId={}", path::CHARGES, office.patient);
    let unbilled = format!("{hers}&unbilledOnly=true");
    let mut found = listed(&office.biller().get(&unbilled).await);
    found.sort();
    assert_eq!(found, waiting);
}

/// Whether there is a claim for a charge is something about the claims.
#[tokio::test]
async fn whoever_may_not_read_claims_does_not_learn_what_nobody_has_billed() {
    let office = Office::open().await;
    let clinician = office.demo.signed_in_as("clinician");
    let hers = format!("{}?patientId={}", path::CHARGES, office.patient);
    assert_eq!(listed(&clinician.get(&hers).await), [office.charge]);
    let unbilled = clinician.get(&format!("{hers}&unbilledOnly=true")).await;
    refused(&unbilled, 403);
}

/// The claim has a copy of the charges, and nobody shows it to them. So what they add would be billed to the patient, and
/// what they take off would still be asked of the payer.
#[tokio::test]
async fn whoever_may_not_read_claims_leaves_the_charges_of_a_billed_visit_alone() {
    use ClaimStatus::{
        Acknowledged, Denied, Draft, Paid, Partial, Rebilled, Rejected, Scrubbed, Submitted, Void,
    };
    let office = Office::open().await;
    let (clinician, biller) = (office.demo.signed_in_as("clinician"), office.biller());
    // The demo practice has billed her other visit.
    let visit = json!({
        "facilityId": office.site, "patientId": office.patient, "providerId": office.provider,
        "class": "AMBULATORY", "status": "COMPLETED", "startedAt": "2026-08-01T09:00:00.000Z",
    });
    let visit = office.demo.insert::<Encounter>(&visit).await.unwrap().id;
    let new_charge = with(office.new_charge(), json!({ "encounterId": visit }));
    let claim = office.claim_in(Draft).await.id;
    let voided = json!({ "status": "VOIDED", "voidReason": "Twice." });
    for (status, stands) in [
        (Draft, true),
        (Scrubbed, true),
        (Submitted, true),
        (Acknowledged, true),
        (Rejected, true),
        (Denied, true),
        (Paid, true),
        (Partial, true),
        (Rebilled, false),
        (Void, false),
    ] {
        let practice = office.demo.open().await.unwrap();
        let this = Filter::default().is("id", claim);
        let changed = json!({ "status": status, "encounterId": visit });
        practice.update::<Claim>(&this, &changed).await.unwrap();
        practice.commit().await.unwrap();

        for (person, is_refused) in [(&clinician, stands), (&biller, false)] {
            let charge = async |more: Value| {
                let charge = with(new_charge.clone(), more);
                office.demo.insert::<ChargeItem>(&charge).await.unwrap().id
            };
            let (open, over) = (charge(json!({})).await, charge(voided.clone()).await);
            let (more, reason) = (
                json!({ "modifiers": ["25"] }),
                json!({ "voidReason": "Twice." }),
            );
            for (answer, expected) in [
                (person.post(path::CHARGES, &new_charge).await, 201),
                (person.patch(&path::charge(open), &more).await, 200),
                (person.post(&path::void_charge(open), &reason).await, 200),
                (just(person, &path::restore_charge(over)).await, 200),
            ] {
                if is_refused {
                    assert_eq!(refused(&answer, 409).detail, ON_A_CLAIM, "{status:?}");
                } else {
                    assert_eq!(answer.status, expected, "{status:?}: {answer}");
                }
            }
            let kept: ChargeItem = office.row(open).await;
            let changed = (
                kept.status == ChargeItemStatus::Voided,
                kept.modifiers.len(),
            );
            assert_eq!(
                changed,
                if is_refused { (false, 0) } else { (true, 1) },
                "{status:?}"
            );
        }
    }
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

/// Two people do it at the same moment, and one of them is told that it is done already.
#[tokio::test]
async fn a_charge_is_voided_once_and_restored_once() {
    let office = Office::open().await;
    let (biller, admin) = (office.biller(), office.demo.signed_in_as("admin"));
    let void = [
        json!({ "voidReason": "One." }),
        json!({ "voidReason": "Other." }),
    ];
    for (address, [one, other], refusal) in [
        (
            path::void_charge(office.charge),
            void,
            "A charge in VOIDED cannot move to VOIDED. It can move to: OPEN.",
        ),
        (
            path::restore_charge(office.charge),
            [json!({}), json!({})],
            "A charge in OPEN cannot move to OPEN. It can move to: VOIDED.",
        ),
    ] {
        let (one, other) = tokio::join!(biller.post(&address, &one), admin.post(&address, &other));
        let (done, late) = if one.status == 200 {
            (one, other)
        } else {
            (other, one)
        };
        let done: ChargeAnswer = told(&done, 200);
        assert_eq!(refused(&late, 409).detail, refusal);
        let row: ChargeItem = office.row(office.charge).await;
        assert_eq!(ChargeAnswer::from(row), done);
    }
}

/// Everything that says something about a charge names it, such as the payments for it. So it has to be the same one again.
#[tokio::test]
async fn a_charge_that_was_voided_by_mistake_is_the_same_as_before_when_it_is_restored() {
    let office = Office::open().await;
    let biller = office.biller();
    for status in ["OPEN", "BILLED"] {
        let charge = with(office.new_charge(), json!({ "status": status }));
        let charge: ChargeItem = office.demo.insert(&charge).await.unwrap();
        let reason = json!({ "voidReason": "Entered twice." });
        let voided = biller.post(&path::void_charge(charge.id), &reason).await;
        assert_eq!(voided.status, 200, "{voided}");
        let answer = just(&biller, &path::restore_charge(charge.id)).await;
        let restored: ChargeAnswer = told(&answer, 200);
        let expected = ChargeAnswer {
            status: ChargeItemStatus::Open,
            updated_at: restored.updated_at,
            ..charge.into()
        };
        assert_eq!(restored, expected);
        assert_eq!(
            ChargeAnswer::from(office.row::<ChargeItem>(restored.id).await),
            restored
        );
    }
}

/// She pays all that is left while a charge is gone, or costs too little. The balance goes on without that, and says it again in
/// the same step in which it comes back.
#[tokio::test]
async fn a_statement_asks_again_for_what_comes_back_on_a_charge() {
    let office = Office::open_with_payments().await;
    let biller = office.biller();
    let mut charges = [Uuid::nil(); 2];
    for charge in &mut charges {
        let new: ChargeAnswer = told(&biller.post(path::CHARGES, &office.new_charge()).await, 201);
        *charge = new.id;
    }
    let [stays, goes] = charges;
    let visit: Encounter = office.row(office.visit).await;
    let day = visit.started_at.day();
    let new = json!({
        "patientId": office.patient, "balanceCents": 25_000, "periodStart": day, "periodEnd": day,
    });
    let statement: Value = told(&biller.post(STATEMENTS, &new).await, 201);
    let statement = statement["id"].as_str().unwrap().parse().unwrap();
    let pays = async |charge: Uuid, cents: i32| {
        let part = json!({
            "patientId": office.patient, "chargeItemId": charge, "amountCents": cents,
        });
        let payment = json!({
            "patientId": office.patient, "source": "PATIENT", "method": "CASH",
            "status": "POSTED", "amountCents": cents, "allocations": [part], "settles": true,
        });
        told::<Value>(&biller.post(PAYMENTS, &payment).await, 201);
        office.row::<Statement>(statement).await.balance_cents
    };
    let says = async |answer: &Answered| {
        told::<ChargeAnswer>(answer, 200);
        office.row::<Statement>(statement).await.balance_cents
    };

    let reason = json!({ "voidReason": "Entered twice." });
    let voided = biller.post(&path::void_charge(goes), &reason).await;
    assert_eq!(says(&voided).await, 25_000);
    assert_eq!(pays(stays, 12_500).await, 0);
    let restored = just(&biller, &path::restore_charge(goes)).await;
    assert_eq!(says(&restored).await, 12_500);

    let costs = async |cents: i32| {
        let price = json!({ "totalPriceCents": cents });
        biller.patch(&path::charge(goes), &price).await
    };
    assert_eq!(says(&costs(2_000).await).await, 12_500);
    assert_eq!(pays(goes, 2_000).await, 0);
    assert_eq!(says(&costs(12_500).await).await, 10_500);
}

/// Nobody has billed it once it is there again, and as long as it is gone nobody has to.
#[tokio::test]
async fn a_charge_that_is_restored_is_still_to_be_billed() {
    let office = Office::open().await;
    let biller = office.biller();
    let charge = office.demo.insert::<ChargeItem>(&office.new_charge()).await;
    let charge = charge.unwrap().id;
    let unbilled = async || {
        let hers = format!("{}?patientId={}", path::CHARGES, office.patient);
        let found = listed(&biller.get(&format!("{hers}&unbilledOnly=true")).await);
        found.contains(&charge)
    };
    assert!(unbilled().await);
    let reason = json!({ "voidReason": "Entered twice." });
    biller.post(&path::void_charge(charge), &reason).await;
    assert!(!unbilled().await);
    just(&biller, &path::restore_charge(charge)).await;
    assert!(unbilled().await);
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
