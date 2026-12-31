//! What an insurer is asked to pay.

use openrunic_database::tables::{
    clinical::Encounter,
    financial::{Claim, ClaimLine},
};
use serde_json::{Value, json};

use crate::{
    code::Coded,
    element::{
        coding, concept, concepts, extension, given, money, newest, quantity, reference, resource,
    },
    system,
};

/// A claim as it was submitted, with its lines and the visit it is for.
///
/// Without a visit there is no clinician to name, and the practice bills in its own name.
///
/// Left out is what came of the claim: when it was sent, received and answered, and what was allowed,
/// paid, written off or left to the patient, which FHIR has in the insurer's answer. So are the numbers
/// and the text of the message it was sent in, the claims it replaces or follows, and the visit, which
/// FHIR would have on every line.
#[must_use]
pub fn claim(row: &Claim, lines: &[ClaimLine], visit: Option<&Encounter>) -> Value {
    let provider = visit.map_or_else(
        || reference("Organization", row.tenant_id),
        |visit| reference("Practitioner", visit.provider_id),
    );
    let diagnosis = |(index, code): (usize, &String)| {
        given(
            concept(system::ICD_10_CM, code),
            |concept| json!({ "sequence": index + 1, "diagnosisCodeableConcept": concept }),
        )
    };

    resource(
        "Claim",
        row.id,
        newest(
            row.updated_at,
            lines
                .iter()
                .map(|line| line.updated_at)
                .chain(visit.map(|visit| visit.updated_at)),
        ),
        json!({
            "extension": [
                extension(system::extension::LOCAL_STATUS, "valueCode", row.status.unsaid()),
                extension(system::extension::CLAIM_FREQUENCY, "valueCode", row.frequency),
            ],
            "status": row.status.code(),
            "type": concept(system::CLAIM_TYPE, "professional"),
            "use": "claim",
            "patient": reference("Patient", row.patient_id),
            "created": row.created_at,
            "insurer": reference("Organization", row.payer_id),
            "provider": provider,
            "priority": concept(system::PROCESS_PRIORITY, "normal"),
            "diagnosis":
                row.diagnosis_codes.iter().enumerate().map(diagnosis).collect::<Vec<_>>(),
            "insurance": [{
                "sequence": 1,
                "focal": true,
                "coverage": reference("Coverage", row.coverage_id),
            }],
            "item": lines.iter().map(item).collect::<Vec<_>>(),
            "total": money(row.total_charged_cents),
        }),
    )
}

/// One line of a claim. What it was made from on the fee sheet is left out.
fn item(line: &ClaimLine) -> Value {
    json!({
        "sequence": line.sequence,
        "diagnosisSequence": line.diagnosis_pointers,
        "productOrService": { "coding": [coding(&line.code_system, &line.code)] },
        "modifier": concepts(system::CPT, &line.modifiers),
        // One of the two. It is a period only when the service went on for longer than a day.
        "servicedDate": line.service_date_to.is_none().then_some(line.service_date_from),
        "servicedPeriod": line
            .service_date_to
            .map(|end| json!({ "start": line.service_date_from, "end": end })),
        "quantity": quantity(line.units, ()),
        "net": money(line.charged_cents),
    })
}
