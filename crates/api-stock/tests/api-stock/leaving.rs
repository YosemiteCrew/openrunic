//! What leaves the shelf.

use openrunic_api_stock::{
    path,
    postings::StockPostingAnswer,
    removals::{AdministrationAnswer, LotDrawn},
};
use openrunic_database::{
    Filter,
    tables::{
        clinical::{Encounter, Immunization, MedicationRequest, PrescriptionFill},
        practice::User,
        stock::{StockLot, StockMovement, StockMovementKind, StockPosting, StockPostingKind},
    },
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{NOBODY, NURSE, Stockroom, TODAY, cartons, done, moved, told, with};

/// Three numbers can be seen, and what leaves the shelf is none of them.
#[tokio::test]
async fn a_course_is_multiplied_out() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let lot = stock.carton(item, "LOT-A", 100.0, json!({})).await;
    let course = json!({ "perDose": 1, "dosesPerDay": 2, "days": 10 });
    let course = json!({ "quantity": null, "course": course });
    let body = stock.for_testina(item, course.clone());
    let posting: StockPostingAnswer = done(&stock.clinician(), path::DISPENSES, &body).await;
    assert_eq!(moved(&posting), [(lot, 20.0)]);
    assert_eq!(posting.movements[0].kind, StockMovementKind::Dispense);
    let given: AdministrationAnswer = done(&stock.clinician(), path::ADMINISTRATIONS, &body).await;
    assert_eq!(moved(&given.posting), [(lot, 20.0)]);
    assert_eq!(stock.stock(item, TODAY).await.on_hand, 60.0);

    // Said in both ways, or in none, it is not clear what is meant.
    let both = json!({ "course": course["course"], "quantity": 20 });
    for amount in [both, json!({ "quantity": null })] {
        for address in [path::DISPENSES, path::ADMINISTRATIONS] {
            let body = stock.for_testina(item, amount.clone());
            let answer = stock.clinician().post(address, &body).await;
            assert_eq!(answer.status, 422, "{address}: {answer}");
        }
    }
}

/// What came last can be what goes off first. Kept back until everything older is gone, it would go off on
/// the shelf.
#[tokio::test]
async fn what_goes_off_first_leaves_first() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let printed =
        |expires: &str, received: &str| json!({ "expiresOn": expires, "receivedOn": received });
    let undated = stock
        .carton(item, "NEVER", 50.0, json!({ "receivedOn": "2025-12-01" }))
        .await;
    let long = stock
        .carton(item, "LONG", 50.0, printed("2027-12-01", "2026-01-01"))
        .await;
    let late = stock
        .carton(item, "LATE", 50.0, printed("2026-09-01", "2026-06-01"))
        .await;
    let early = stock
        .carton(item, "EARLY", 50.0, printed("2026-09-01", "2026-02-01"))
        .await;
    let take = async |quantity: u32| {
        let body = stock.for_testina(item, json!({ "quantity": quantity }));
        moved(&done(&stock.clinician(), path::DISPENSES, &body).await)
    };
    // Of two that go off on the same day it is the one that came first.
    assert_eq!(take(30).await, [(early, 30.0)]);
    // One that may be split comes out of as many as it takes, as one thing that happened.
    assert_eq!(take(80).await, [(early, 20.0), (late, 50.0), (long, 10.0)]);
    assert_eq!(take(50).await, [(long, 40.0), (undated, 10.0)]);
    let lots = stock.stock(item, TODAY).await.lots;
    assert_eq!(
        cartons(&lots),
        [
            ("EARLY", 0.0),
            ("LATE", 0.0),
            ("LONG", 0.0),
            ("NEVER", 40.0)
        ]
    );
}

#[tokio::test]
async fn nothing_is_handed_out_when_there_is_not_enough() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    stock.carton(item, "LOT-A", 10.0, json!({})).await;
    stock.carton(item, "LOT-B", 10.0, json!({})).await;
    stock
        .carton_at(stock.annex, item, "LOT-C", 100.0, json!({}))
        .await;
    let before = stock.written().await;
    let short = "Only 20 of 40 could be allocated from the lots on the shelf.";
    // Whoever stands in front of both cartons has to be told more than that there is nothing.
    let split = "There is enough stock in total, but no single lot holds 15 and the request was marked \
                 indivisible.";
    for address in [path::DISPENSES, path::ADMINISTRATIONS] {
        let wish = async |changes: Value| {
            let body = stock.for_testina(item, changes);
            told(&stock.clinician().post(address, &body).await)
        };
        assert_eq!(
            wish(json!({ "quantity": 40 })).await,
            json!([409, short, {}])
        );
        let undivided = json!({ "quantity": 15, "divisible": false });
        assert_eq!(wish(undivided).await, json!([409, split, {}]));
        assert_eq!(stock.written().await, before, "{address}");
    }
    // What was undone is not in the trail either, where it would read as something that happened.
    assert_eq!(stock.entries("stock.posting.created").await.len(), 3);
    assert_eq!(stock.entries("stock.posted").await.len(), 3);
    let undivided = stock.for_testina(item, json!({ "quantity": 10, "divisible": false }));
    done::<Value>(&stock.clinician(), path::DISPENSES, &undivided).await;
}

/// Whoever names somebody the practice does not have is told that, and not how much there is.
#[tokio::test]
async fn a_patient_who_is_not_there_is_missed_before_the_stock_is() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    let lot = stock.carton(item, "LOT-A", 1.0, json!({})).await;
    let wish = stock.for_testina(item, json!({ "patientId": NOBODY }));
    let waste = json!({
        "facilityId": stock.main, "occurredOn": TODAY, "lotId": lot, "quantity": 20, "reason": "R",
        "patientId": NOBODY, "witnessedById": NOBODY,
    });
    let nobody = json!([404, "No such patient.", {}]);
    for (address, body) in [
        (path::DISPENSES, &wish),
        (path::ADMINISTRATIONS, &wish),
        (path::WASTAGES, &waste),
    ] {
        let answer = stock.clinician().post(address, body).await;
        assert_eq!(told(&answer), nobody, "{address}");
    }
}

#[tokio::test]
async fn nothing_is_taken_from_a_carton_that_may_not_be_used() {
    let stock = Stockroom::open().await;
    let lot = |item: Uuid, changes: Value| {
        let lot = json!({
            "itemId": item, "facilityId": stock.main, "lotNumber": "LOT-A", "receivedOn": "2026-08-01",
        });
        with(lot, changes)
    };
    let reasons = [
        (
            "QUARANTINED",
            json!({ "status": "QUARANTINED" }),
            "quarantined",
        ),
        ("RECALLED", json!({ "status": "RECALLED" }), "recalled"),
        ("RETIRED", json!({ "status": "RETIRED" }), "retired"),
        ("EXPIRED", json!({ "expiresOn": "2026-08-16" }), "expired"),
        (
            "OPENED",
            json!({ "openedOn": "2026-08-01", "beyondUseDays": 7, "expiresOn": "2027-12-01" }),
            "beyond-use date",
        ),
    ];
    for (sku, changes, reason) in reasons {
        let item = stock.item(json!({ "sku": sku })).await;
        let lot: StockLot = stock.add(lot(item, changes)).await;
        // The delivery is behind the back of the API as well, because it would begin a history.
        let posting: StockPosting = stock.charted(stock.testina).await;
        let movement = json!({
            "postingId": posting.id, "lotId": lot.id, "itemId": item, "facilityId": stock.main,
            "kind": "RECEIPT", "quantity": 10, "occurredOn": "2026-08-01", "actorId": NOBODY, "lotSeq": 1,
        });
        stock.add::<StockMovement>(movement).await;
        let body = stock.for_testina(item, json!({ "quantity": 2 }));
        let answer = stock.clinician().post(path::DISPENSES, &body).await;
        assert_eq!(answer.status, 409, "{sku}: {answer}");
        // It is there, and nobody can have it: two questions with two answers.
        let shelf = stock.stock(item, TODAY).await;
        assert_eq!(
            (shelf.on_hand, shelf.usable, shelf.lots.len()),
            (10.0, 0.0, 0)
        );
        let told = shelf.unusable[0].unusable_reason.as_deref().unwrap();
        assert!(told.contains(reason), "{told}");
    }
}

#[tokio::test]
async fn a_quantity_that_comes_to_nothing_or_to_too_much_is_refused() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    stock.carton(item, "LOT-A", 5.0, json!({})).await;
    let before = stock.written().await;
    let wish = async |amount: Value| {
        let body = stock.for_testina(item, amount);
        told(&stock.clinician().post(path::DISPENSES, &body).await)
    };
    let course = |per_dose: f64, per_day: f64, days: f64| {
        let course = json!({ "perDose": per_dose, "dosesPerDay": per_day, "days": days });
        json!({ "quantity": null, "course": course })
    };
    let answer = wish(json!({ "quantity": 1e308 })).await;
    assert!(
        answer[0] == 422 && answer[2]["quantity"].is_string(),
        "{answer}"
    );
    // Each of the three fits, and what they come to does not.
    let answer = wish(course(9e9, 9e9, 10.0)).await;
    let detail = "The dispensed quantity is not usable.";
    assert_eq!((&answer[0], &answer[1]), (&json!(422), &json!(detail)));
    assert!(answer[2]["course"].is_string(), "{answer}");
    let answer = wish(course(0.000_001, 0.000_001, 1.0)).await;
    let detail = "The dispensed quantity rounds to nothing on the stock grid.";
    let why = json!({ "quantity": "must be at least one six-decimal stock unit" });
    assert_eq!(answer, json!([422, detail, why]));
    assert_eq!(stock.written().await, before);
}

#[tokio::test]
async fn a_prescription_that_is_handed_out_has_one_more_fill() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    stock.carton(item, "LOT-A", 100.0, json!({})).await;
    let prescription: MedicationRequest = stock.charted(stock.testina).await;
    let visit: Encounter = stock.charted(stock.testina).await;
    let body = json!({
        "prescriptionId": prescription.id, "encounterId": visit.id, "note": "At the counter.",
    });
    let body = stock.for_testina(item, body);
    let posting: StockPostingAnswer = done(&stock.clinician(), path::DISPENSES, &body).await;
    assert_eq!(
        (posting.kind, posting.patient_id),
        (StockPostingKind::Dispense, Some(stock.testina))
    );
    let against = (posting.prescription_id, posting.encounter_id);
    assert_eq!(against, (Some(prescription.id), Some(visit.id)));
    assert_eq!(posting.note.as_deref(), Some("At the counter."));
    let fill: Vec<PrescriptionFill> = stock
        .demo
        .rows(&Filter::default().is("stockPostingId", posting.id))
        .await
        .unwrap();
    let fill: Vec<_> = fill
        .iter()
        .map(|fill| (fill.prescription_id, fill.patient_id, fill.filled_on))
        .collect();
    assert_eq!(
        fill,
        [(prescription.id, stock.testina, posting.occurred_on)]
    );

    // Without a prescription there is nothing to fill.
    let before = stock.written().await;
    done::<Value>(
        &stock.clinician(),
        path::DISPENSES,
        &stock.for_testina(item, json!({})),
    )
    .await;
    let after = stock.written().await;
    assert_eq!((after[3], after[5]), (before[3] + 1, before[5]));
}

/// What left the shelf would be in two charts that disagree, and nobody could say later which is right.
#[tokio::test]
async fn nothing_of_somebody_else_is_named() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    stock.carton(item, "LOT-A", 100.0, json!({})).await;
    let others = Filter::default().is_none_of("patientId", [stock.testina]);
    let visits: Vec<Encounter> = stock.demo.rows(&others).await.unwrap();
    let other = visits[0].patient_id;
    let prescription: MedicationRequest = stock.charted(other).await;
    let dose: Immunization = stock.charted(other).await;
    let before = stock.written().await;
    let wish = async |address: &str, field: &str, id: Uuid| {
        let body = stock.for_testina(item, json!({ field: id }));
        told(&stock.keeper().post(address, &body).await)
    };
    let visit = "The encounter does not belong to that patient.";
    let visit = json!([400, visit, { "encounterId": "belongs to another patient" }]);
    let (dispenses, administrations) = (path::DISPENSES, path::ADMINISTRATIONS);
    assert_eq!(wish(dispenses, "encounterId", visits[0].id).await, visit);
    assert_eq!(
        wish(administrations, "encounterId", visits[0].id).await,
        visit
    );
    let why = json!({ "prescriptionId": "the prescription names another patient" });
    let detail = "That prescription belongs to a different patient.";
    let answer = wish(dispenses, "prescriptionId", prescription.id).await;
    assert_eq!(answer, json!([422, detail, why]));
    let why = json!({ "immunizationId": "the immunisation names another patient" });
    let detail = "That immunisation belongs to a different patient.";
    let answer = wish(administrations, "immunizationId", dose.id).await;
    assert_eq!(answer, json!([422, detail, why]));

    for (address, field, detail) in [
        (dispenses, "patientId", "No such patient."),
        (dispenses, "encounterId", "No such encounter."),
        (dispenses, "prescriptionId", "No such prescription."),
        (administrations, "patientId", "No such patient."),
        (administrations, "immunizationId", "No such immunisation."),
    ] {
        assert_eq!(
            wish(address, field, NOBODY).await,
            json!([404, detail, {}]),
            "{address}"
        );
    }
    assert_eq!(stock.written().await, before);
}

/// Whoever records the dose takes the number from the answer, and not from the box.
#[tokio::test]
async fn a_dose_names_the_carton_it_came_from() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({ "sku": "VAX-1", "unit": "mL" })).await;
    let first = stock
        .carton(item, "VIAL-77", 10.0, json!({ "expiresOn": "2027-03-31" }))
        .await;
    // It is booked in later, and came first.
    let second = stock
        .carton(item, "VIAL-88", 10.0, json!({ "receivedOn": "2026-07-01" }))
        .await;
    let dose: Immunization = stock.charted(stock.testina).await;
    let visit: Encounter = stock.charted(stock.testina).await;
    let body = json!({
        "quantity": 0.5, "divisible": false, "encounterId": visit.id, "immunizationId": dose.id,
        "note": "Left deltoid.",
    });
    let body = stock.for_testina(item, body);
    let given: AdministrationAnswer = done(&stock.clinician(), path::ADMINISTRATIONS, &body).await;
    let posting = &given.posting;
    assert_eq!(posting.kind, StockPostingKind::Administration);
    assert_eq!(
        (posting.encounter_id, posting.immunization_id),
        (Some(visit.id), Some(dose.id))
    );
    assert_eq!(
        (posting.patient_id, posting.note.as_deref()),
        (Some(stock.testina), Some("Left deltoid."))
    );
    assert_eq!(posting.movements[0].kind, StockMovementKind::Administer);
    let drawn = |lot_id, number: &str, expires: Option<&str>, quantity| LotDrawn {
        lot_id,
        lot_number: number.to_owned(),
        expires_on: expires.map(|day| serde_json::from_value(json!(day)).unwrap()),
        quantity,
    };
    assert_eq!(
        given.lots,
        [drawn(first, "VIAL-77", Some("2027-03-31"), 0.5)]
    );

    // One that does not go off has no day, and none is made up for it. The cartons are in the order in
    // which they came.
    let body = stock.for_testina(item, json!({ "quantity": 10 }));
    let given: AdministrationAnswer = done(&stock.clinician(), path::ADMINISTRATIONS, &body).await;
    let expected = [
        drawn(second, "VIAL-88", None, 0.5),
        drawn(first, "VIAL-77", Some("2027-03-31"), 9.5),
    ];
    assert_eq!(given.lots, expected);
}

#[tokio::test]
async fn what_is_thrown_away_comes_out_of_the_carton_it_was_drawn_from() {
    let stock = Stockroom::open().await;
    let item = stock.item(json!({})).await;
    stock
        .carton(item, "SEALED", 20.0, json!({ "expiresOn": "2026-09-01" }))
        .await;
    let lot = stock
        .carton(item, "LOT-A", 20.0, json!({ "expiresOn": "2027-09-01" }))
        .await;
    let waste = json!({
        "facilityId": stock.main, "occurredOn": TODAY, "lotId": lot, "quantity": 3,
        "reason": " dropped on the floor ", "patientId": stock.testina, "note": "The rest of a dose.",
    });
    let clinician = stock.clinician();
    let posting: StockPostingAnswer = done(&clinician, path::WASTAGES, &waste).await;
    assert_eq!(
        (posting.kind, posting.patient_id),
        (StockPostingKind::Wastage, Some(stock.testina))
    );
    assert_eq!(posting.note.as_deref(), Some("The rest of a dose."));
    let line = &posting.movements[0];
    let expected = (
        lot,
        StockMovementKind::Waste,
        3.0,
        Some("dropped on the floor"),
    );
    assert_eq!(
        (
            line.lot_id,
            line.kind,
            line.quantity,
            line.reason.as_deref()
        ),
        expected
    );
    let held = stock.stock(item, TODAY).await.lots;
    assert_eq!(cartons(&held), [("SEALED", 20.0), ("LOT-A", 17.0)]);

    let before = stock.written().await;
    let refused = async |changes: Value| {
        told(
            &clinician
                .post(path::WASTAGES, &with(waste.clone(), changes))
                .await,
        )
    };
    let detail = "Lot LOT-A held 17 on 2026-08-17, so 25 cannot be wasted from it.";
    assert_eq!(
        refused(json!({ "quantity": 25 })).await,
        json!([409, detail, {}])
    );
    // On that day it had not come yet.
    let detail = "Lot LOT-A held 0 on 2026-07-31, so 3 cannot be wasted from it.";
    assert_eq!(
        refused(json!({ "occurredOn": "2026-07-31" })).await,
        json!([409, detail, {}])
    );
    let elsewhere = stock
        .carton_at(stock.annex, item, "LOT-A", 20.0, json!({}))
        .await;
    let nothing = json!([404, "No such stock lot.", {}]);
    assert_eq!(refused(json!({ "lotId": elsewhere })).await, nothing);
    assert_eq!(refused(json!({ "lotId": NOBODY })).await, nothing);
    let nobody = json!([404, "No such patient.", {}]);
    assert_eq!(refused(json!({ "patientId": NOBODY })).await, nobody);
    assert_eq!(refused(json!({ "reason": null })).await[0], 422);
    let after = stock.written().await;
    assert_eq!(after[3], before[3] + 1, "only the delivery is written down");
}

#[tokio::test]
async fn a_controlled_substance_is_not_destroyed_without_a_second_person() {
    let stock = Stockroom::open().await;
    let item = stock
        .item(json!({ "sku": "FENT-25", "unit": "patch", "controlled": true }))
        .await;
    let lot = stock.carton(item, "PATCH-1", 10.0, json!({})).await;
    let before = stock.written().await;
    let keeper = stock.keeper();
    let waste = |witness: Value| {
        json!({
            "facilityId": stock.main, "occurredOn": TODAY, "lotId": lot, "quantity": 1,
            "reason": "declined", "witnessedById": witness,
        })
    };
    let alone = with(waste(Value::Null), json!({ "witnessedById": null }));
    let answer = told(&keeper.post(path::WASTAGES, &alone).await);
    let why = json!({ "witnessedById": "FENT-25 is a controlled substance" });
    let detail = "Destroying a controlled substance needs a witness.";
    assert_eq!(answer, json!([422, detail, why]));
    // To name oneself is to have been alone.
    let answer = told(
        &keeper
            .post(path::WASTAGES, &waste(json!(keeper.user)))
            .await,
    );
    let why = json!({ "witnessedById": "names the person who is posting this" });
    assert_eq!(
        answer,
        json!([422, "The witness has to be a second person.", why])
    );
    let answer = told(&keeper.post(path::WASTAGES, &waste(json!(NOBODY))).await);
    assert_eq!(answer, json!([404, "No such witness.", {}]));
    // They have left, or have never been there. The ledger would say for good that they watched.
    for status in ["INVITED", "SUSPENDED", "DEACTIVATED"] {
        let person = json!({
            "email": format!("{}@example.org", status.to_lowercase()), "givenName": "Exampla",
            "familyName": "Formerly", "status": status,
        });
        let person: User = stock.demo.insert(&person).await.unwrap();
        let answer = told(&keeper.post(path::WASTAGES, &waste(json!(person.id))).await);
        let why = json!({ "witnessedById": "names an account that is not active" });
        let detail = "The witness has to be somebody who works here.";
        assert_eq!(answer, json!([422, detail, why]), "{status}");
    }
    assert_eq!(stock.written().await, before);

    let somebody = stock.demo.id_of::<User>("email", NURSE).await.unwrap();
    let posting: StockPostingAnswer = done(&keeper, path::WASTAGES, &waste(json!(somebody))).await;
    let people = (posting.posted_by_id, posting.witnessed_by_id);
    assert_eq!(people, (keeper.user, Some(somebody)));
}
