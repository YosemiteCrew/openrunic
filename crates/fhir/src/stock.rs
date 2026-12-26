//! What left the shelf for a patient.

use std::collections::BTreeSet;

use openrunic_database::tables::stock::{StockItem, StockLot, StockMovement, StockPosting};
use serde_json::{Value, json};

use crate::{
    element::{coding, count, extension, newest, reference, resource, said},
    system,
};

/// Medicine that was handed to a patient, out of the lots it came from.
///
/// This is not the prescription. A prescription says what somebody meant the patient to have, and this
/// says what they were given, how much of it and from which lots, which is what a recall asks about.
///
/// It is always complete, because the ledger only has what already left the shelf.
///
/// Left out are the site, who was there as a witness, the practice's own notes and references, and how
/// it keeps its stock. A posting can also be about a vaccine, which goes out as an `Immunization`.
#[must_use]
pub fn medication_dispense(
    row: &StockPosting,
    item: &StockItem,
    movements: &[StockMovement],
    lots: &[StockLot],
) -> Value {
    // The ledger counts in millionths and so does this: 0.1 and 0.2 do not add up to 0.3 in binary.
    let millionths: f64 = movements
        .iter()
        .map(|movement| (movement.quantity * 1e6).round())
        .sum();
    // Without a movement nobody knows how much it was, which is not the same as nothing.
    let quantity = (!movements.is_empty()).then_some(millionths / 1e6);
    // A lot that came from another supplier says which package it was, and any other is what the practice
    // usually orders.
    let usual = said(&item.ndc_code);
    let packages: BTreeSet<_> = lots
        .iter()
        .map(|lot| said(&lot.ndc_code).or(usual))
        .chain(lots.is_empty().then_some(usual))
        .collect();
    let mut codes = vec![coding(system::RXNORM, &item.rxnorm_code)];
    codes.extend(packages.iter().map(|package| coding(system::NDC, package)));
    let lot = |lot: &StockLot| {
        extension(
            system::extension::DISPENSE_LOT,
            "valueString",
            &lot.lot_number,
        )
    };

    resource(
        "MedicationDispense",
        row.id,
        newest(
            row.updated_at,
            movements
                .iter()
                .map(|movement| movement.updated_at)
                .chain(lots.iter().map(|lot| lot.updated_at))
                .chain([item.updated_at]),
        ),
        json!({
            "extension": lots.iter().map(lot).collect::<Vec<_>>(),
            "status": "completed",
            "medicationCodeableConcept": { "coding": codes, "text": item.name },
            "subject": reference("Patient", row.patient_id),
            "context": reference("Encounter", row.encounter_id),
            "performer": [{ "actor": reference("Practitioner", row.posted_by_id) }],
            "authorizingPrescription": [reference("MedicationRequest", row.prescription_id)],
            "quantity": count(quantity, &item.unit),
            // The day is all the ledger has. A time with it would be made up, and midnight in one
            // place is the day before in another.
            "whenHandedOver": row.occurred_on,
        }),
    )
}
