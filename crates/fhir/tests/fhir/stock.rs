use openrunic_database::tables::stock as tables;
use openrunic_fhir::medication_dispense;
use serde_json::{Value, json};

use crate::support::{
    ANOTHER_ROW, CHANGED, CLINICIAN, ORDER, PATIENT, ROW, SITE, SOMETHING, VISIT, lost, read, row,
    sent, sparse, to, with,
};

fn a_dispense() -> Value {
    row(json!({
        "kind": "DISPENSE",
        "facilityId": SITE,
        "patientId": PATIENT,
        "encounterId": VISIT,
        "prescriptionId": ORDER,
        "immunizationId": SOMETHING,
        "occurredOn": "2026-08-17",
        "postedById": CLINICIAN,
        "witnessedById": SOMETHING,
        "reference": "counter 2",
        "note": "Last bottle",
    }))
}

fn an_item() -> Value {
    row(json!({
        "sku": "LIS-10",
        "name": "Lisinopril 10 mg tablet",
        "unit": "tablet",
        "rxnormCode": "314076",
        "ndcCode": "00071-0222-23",
        "cvxCode": "150",
        "packSize": 100,
        "reorderLevel": 200,
        "controlled": false,
        "controlledSchedule": "IV",
        "active": true,
    }))
}

fn a_movement() -> Value {
    row(json!({
        "postingId": SOMETHING,
        "lotId": SOMETHING,
        "itemId": SOMETHING,
        "facilityId": SITE,
        "kind": "DISPENSE",
        "quantity": 20,
        "occurredOn": "2026-08-17",
        "actorId": CLINICIAN,
        "reason": "Dispensed",
        "correctsMovementId": SOMETHING,
        "lotSeq": 1,
    }))
}

fn a_lot() -> Value {
    row(json!({
        "itemId": SOMETHING,
        "facilityId": SITE,
        "lotNumber": "L-0001",
        "status": "AVAILABLE",
        "expiresOn": "2027-06-30",
        "openedOn": "2026-08-01",
        "beyondUseDays": 90,
        "manufacturer": "Example Pharma",
        "ndcCode": "00071-0222-24",
        "receivedOn": "2026-07-01",
    }))
}

/// What is sent for a dispense of these movements out of these lots.
fn dispensed(movements: &[Value], lots: &[Value]) -> Value {
    sent(medication_dispense(
        &read(&a_dispense()),
        &read(&an_item()),
        &movements.iter().map(read).collect::<Vec<_>>(),
        &lots.iter().map(read).collect::<Vec<_>>(),
    ))
}

#[test]
fn a_dispense_is_a_medication_dispense() {
    let row = a_dispense();
    let write = |row: &tables::StockPosting| {
        medication_dispense(
            row,
            &read(&an_item()),
            &[read(&a_movement())],
            &[read(&a_lot())],
        )
    };

    assert_eq!(
        sent(write(&read(&row))),
        json!({
            "resourceType": "MedicationDispense",
            "id": ROW,
            "meta": { "lastUpdated": CHANGED },
            "extension": [{
                "url": "https://openrunic.org/fhir/StructureDefinition/dispense-lot-number",
                "valueString": "L-0001",
            }],
            "status": "completed",
            "medicationCodeableConcept": {
                "coding": [
                    { "system": "http://www.nlm.nih.gov/research/umls/rxnorm", "code": "314076" },
                    { "system": "http://hl7.org/fhir/sid/ndc", "code": "00071-0222-24" },
                ],
                "text": "Lisinopril 10 mg tablet",
            },
            "subject": to("Patient", PATIENT),
            "context": to("Encounter", VISIT),
            "performer": [{ "actor": to("Practitioner", CLINICIAN) }],
            "authorizingPrescription": [to("MedicationRequest", ORDER)],
            "quantity": { "value": 20, "unit": "tablet" },
            "whenHandedOver": "2026-08-17",
        })
    );
    let left_out = [
        "createdAt",
        "facilityId",
        "immunizationId",
        "kind",
        "note",
        "reference",
        "tenantId",
        "witnessedById",
    ];
    assert_eq!(lost(&row, write), left_out);
    assert_eq!(lost(&sparse::<tables::StockPosting>(&row), write), left_out);
}

#[test]
fn a_dispense_says_what_was_handed_over_and_not_how_it_is_kept() {
    let item = |row: &tables::StockItem| {
        medication_dispense(
            &read(&a_dispense()),
            row,
            &[read(&a_movement())],
            &[read(&with(&a_lot(), json!({ "ndcCode": null })))],
        )
    };
    let movement = |row: &tables::StockMovement| {
        medication_dispense(
            &read(&a_dispense()),
            &read(&an_item()),
            std::slice::from_ref(row),
            &[],
        )
    };
    let lot = |row: &tables::StockLot| {
        medication_dispense(
            &read(&a_dispense()),
            &read(&an_item()),
            &[],
            std::slice::from_ref(row),
        )
    };

    assert_eq!(
        lost(&an_item(), item),
        [
            "active",
            "controlled",
            "controlledSchedule",
            "createdAt",
            "cvxCode",
            "id",
            "packSize",
            "reorderLevel",
            "sku",
            "tenantId",
        ]
    );
    assert_eq!(
        lost(&a_movement(), movement),
        [
            "actorId",
            "correctsMovementId",
            "createdAt",
            "facilityId",
            "id",
            "itemId",
            "kind",
            "lotId",
            "lotSeq",
            "occurredOn",
            "postingId",
            "reason",
            "tenantId",
        ]
    );
    assert_eq!(
        lost(&a_lot(), lot),
        [
            "beyondUseDays",
            "createdAt",
            "expiresOn",
            "facilityId",
            "id",
            "itemId",
            "manufacturer",
            "openedOn",
            "receivedOn",
            "status",
            "tenantId",
        ]
    );
}

#[test]
fn a_dispense_out_of_two_lots_names_both() {
    let other = with(
        &a_lot(),
        json!({ "id": ANOTHER_ROW, "lotNumber": "L-0002", "ndcCode": null }),
    );
    let dispense = dispensed(&[a_movement(), a_movement()], &[a_lot(), other]);

    let url = "https://openrunic.org/fhir/StructureDefinition/dispense-lot-number";
    assert_eq!(
        dispense["extension"],
        json!([
            { "url": url, "valueString": "L-0001" },
            { "url": url, "valueString": "L-0002" },
        ])
    );
    assert_eq!(
        dispense["quantity"],
        json!({ "value": 40, "unit": "tablet" })
    );
    // The first is another supplier's package, and the second is the usual one.
    let ndc = "http://hl7.org/fhir/sid/ndc";
    assert_eq!(
        dispense["medicationCodeableConcept"]["coding"],
        json!([
            { "system": "http://www.nlm.nih.gov/research/umls/rxnorm", "code": "314076" },
            { "system": ndc, "code": "00071-0222-23" },
            { "system": ndc, "code": "00071-0222-24" },
        ])
    );
}

#[test]
fn a_package_that_came_from_two_lots_is_said_once() {
    for nothing in [json!(null), json!("")] {
        let usual = with(&a_lot(), json!({ "ndcCode": nothing }));
        let dispense = dispensed(&[a_movement()], &[usual.clone(), usual]);

        assert_eq!(
            dispense["medicationCodeableConcept"]["coding"],
            json!([
                { "system": "http://www.nlm.nih.gov/research/umls/rxnorm", "code": "314076" },
                { "system": "http://hl7.org/fhir/sid/ndc", "code": "00071-0222-23" },
            ])
        );
    }
}

#[test]
fn quantities_add_up_as_the_ledger_counts_them() {
    let of = |quantity: f64| with(&a_movement(), json!({ "quantity": quantity }));

    assert_eq!(
        dispensed(&[of(0.1), of(0.2)], &[a_lot()])["quantity"]["value"],
        0.3
    );
    assert_eq!(
        dispensed(&[of(0.000_001), of(2.0)], &[a_lot()])["quantity"]["value"],
        2.000_001
    );
    assert_eq!(dispensed(&[of(0.0)], &[a_lot()])["quantity"]["value"], 0);
}

#[test]
fn what_is_not_in_the_ledger_is_not_made_up() {
    let dispense = dispensed(&[], &[]);

    // That nobody wrote down how much it was does not make it none.
    assert_eq!(dispense.get("quantity"), None);
    assert_eq!(dispense.get("extension"), None);
    // Which package the practice usually orders is still known.
    assert_eq!(
        dispense["medicationCodeableConcept"]["coding"][1],
        json!({ "system": "http://hl7.org/fhir/sid/ndc", "code": "00071-0222-23" })
    );
}

#[test]
fn a_dispense_changed_when_the_last_part_of_it_did() {
    let later = |row: &Value| with(row, json!({ "updatedAt": "2026-08-19T00:00:00.000Z" }));
    let changed = |item: &Value, movement: &Value, lot: &Value| {
        sent(medication_dispense(
            &read(&a_dispense()),
            &read(item),
            &[read(movement)],
            &[read(lot)],
        ))["meta"]["lastUpdated"]
            .clone()
    };
    let (item, movement, lot) = (an_item(), a_movement(), a_lot());

    assert_eq!(changed(&item, &movement, &lot), "2026-08-17T10:00:00.000Z");
    assert_eq!(
        changed(&later(&item), &movement, &lot),
        "2026-08-19T00:00:00.000Z"
    );
    assert_eq!(
        changed(&item, &later(&movement), &lot),
        "2026-08-19T00:00:00.000Z"
    );
    assert_eq!(
        changed(&item, &movement, &later(&lot)),
        "2026-08-19T00:00:00.000Z"
    );
}
