//! What happened at a visit, and what is known about the patient because of it.

use openrunic_database::tables::clinical::{
    AllergyIntolerance, Condition, ConditionCategory, ConditionClinicalStatus,
    ConditionVerificationStatus, Encounter, Immunization, MedicationRequest, MedicationStatement,
    Observation, ObservationCategory, Procedure,
};
use openrunic_schema::unit_in_words;
use serde_json::{Value, json};

use crate::{
    code::Coded,
    element::{
        coding, compared, concept, concepts, count, date_time, extension, given, identifier,
        quantity, reference, resource, said,
    },
    system,
};

/// A visit.
///
/// When it was signed and by whom is left out: what a clinician signs is the note, and the visit only
/// repeats it.
#[must_use]
pub fn encounter(row: &Encounter) -> Value {
    resource(
        "Encounter",
        row.id,
        row.updated_at,
        json!({
            "status": row.status.code(),
            "class": coding(system::ACT_CODE, row.class.code()),
            "subject": reference("Patient", row.patient_id),
            "participant": [{ "individual": reference("Practitioner", row.provider_id) }],
            "appointment": [reference("Appointment", row.appointment_id)],
            "period": { "start": row.started_at, "end": row.ended_at },
            "reasonCode": [{ "coding": [coding("", &row.reason_code)], "text": row.reason_text }],
            "location": [{ "location": reference("Location", row.facility_id) }],
        }),
    )
}

/// A problem, a diagnosis, or an operation in the past.
///
/// FHIR lets no condition have an end while its status says that it is still there, and lets one that
/// was entered in error have no status at all. The end and the status are left out then.
///
/// Who recorded it is left out, because the audit log says so and goes out as `Provenance`.
#[must_use]
pub fn condition(row: &Condition) -> Value {
    let status = (row.verification_status != ConditionVerificationStatus::EnteredInError)
        .then_some(row.clinical_status);
    let is_over = matches!(
        status,
        Some(
            ConditionClinicalStatus::Inactive
                | ConditionClinicalStatus::Remission
                | ConditionClinicalStatus::Resolved
        )
    );
    let category = match row.category {
        ConditionCategory::ProblemListItem => {
            coding(system::CONDITION_CATEGORY, "problem-list-item")
        }
        ConditionCategory::EncounterDiagnosis => {
            coding(system::CONDITION_CATEGORY, "encounter-diagnosis")
        }
        ConditionCategory::Surgery => coding(system::LOCAL_CONDITION_CATEGORY, "surgery"),
        ConditionCategory::Dental => coding(system::LOCAL_CONDITION_CATEGORY, "dental"),
    };

    resource(
        "Condition",
        row.id,
        row.updated_at,
        json!({
            "clinicalStatus": concept(system::CONDITION_CLINICAL, status.map(Coded::code)),
            "verificationStatus":
                concept(system::CONDITION_VERIFICATION, row.verification_status.code()),
            "category": [{ "coding": [category] }],
            "severity": concept(system::SNOMED, &row.severity_code),
            "code": {
                "coding": [
                    coding(&row.code_system, &row.code),
                    coding(system::SNOMED, &row.snomed_code),
                ],
                "text": row.display,
            },
            "bodySite": [concept(system::SNOMED, &row.body_site_code)],
            "subject": reference("Patient", row.patient_id),
            "encounter": reference("Encounter", row.encounter_id),
            "onsetDateTime": row.onset_date,
            "abatementDateTime": row.abatement_date.filter(|_| is_over),
            "recordedDate": row.recorded_at,
            "note": [{ "text": row.note }],
        }),
    )
}

/// Something done to a patient.
///
/// Who recorded it, and when, is left out: the audit log says so and goes out as `Provenance`.
#[must_use]
pub fn procedure(row: &Procedure) -> Value {
    resource(
        "Procedure",
        row.id,
        row.updated_at,
        json!({
            "status": row.status.code(),
            "statusReason": { "text": row.not_done_reason },
            "code": {
                "coding": [
                    coding(&row.code_system, &row.code),
                    coding(system::SNOMED, &row.snomed_code),
                ],
                "text": row.display,
            },
            "subject": reference("Patient", row.patient_id),
            "encounter": reference("Encounter", row.encounter_id),
            // One of the two. It is a period only when somebody recorded the end.
            "performedDateTime": row.performed_end.is_none().then_some(row.performed_start),
            "performedPeriod": row
                .performed_end
                .map(|end| json!({ "start": row.performed_start, "end": end })),
            "performer": [{ "actor": reference("Practitioner", row.performed_by_id) }],
            "bodySite": [concept(system::SNOMED, &row.body_site_code)],
            "outcome": concept(system::SNOMED, &row.outcome_code),
            "note": [{ "text": row.note }],
        }),
    )
}

/// A medicine the patient takes, whoever prescribed it.
#[must_use]
pub fn medication_statement(row: &MedicationStatement) -> Value {
    resource(
        "MedicationStatement",
        row.id,
        row.updated_at,
        json!({
            "extension":
                [extension(system::extension::MEDICATION_SOURCE, "valueCode", row.source)],
            "status": row.status.code(),
            "medicationCodeableConcept": {
                "coding": [coding(system::RXNORM, &row.rxnorm_code)],
                "text": row.display,
            },
            "subject": reference("Patient", row.patient_id),
            "context": reference("Encounter", row.encounter_id),
            "effectivePeriod": { "start": row.effective_start, "end": row.effective_end },
            "dateAsserted": row.reported_at,
            "dosage": [{ "text": row.sig_text }],
            "note": [{ "text": row.note }],
        }),
    )
}

/// A prescription.
///
/// Left out are the instructions as the prescriber put them together, because the sentence that came
/// of it is there; the schedule of a controlled medicine, which follows from the medicine; and how the
/// prescription travelled to the pharmacy.
#[must_use]
pub fn medication_request(row: &MedicationRequest) -> Value {
    resource(
        "MedicationRequest",
        row.id,
        row.updated_at,
        json!({
            "extension":
                [extension(system::extension::LOCAL_STATUS, "valueCode", row.status.unsaid())],
            "status": row.status.code(),
            "intent": row.intent.code(),
            "medicationCodeableConcept": {
                "coding": [
                    coding(system::RXNORM, &row.rxnorm_code),
                    coding(system::NDC, &row.ndc_code),
                ],
                "text": row.display,
            },
            "subject": reference("Patient", row.patient_id),
            "encounter": reference("Encounter", row.encounter_id),
            "authoredOn": row.written_at,
            "requester": reference("Practitioner", row.prescriber_id),
            "dosageInstruction": [{ "text": row.sig_text }],
            "dispenseRequest": {
                "quantity": count(row.quantity, &row.quantity_unit),
                "numberOfRepeatsAllowed": row.refills,
                "expectedSupplyDuration": quantity(row.days_supply, "d"),
                "performer": {
                    "identifier": identifier(system::NCPDP, &row.pharmacy_ncpdp_id),
                    "display": row.pharmacy_name,
                },
            },
            "substitution": { "allowedBoolean": !row.dispense_as_written },
        }),
    )
}

/// What the patient cannot take, eat or be near.
///
/// Who recorded it is left out, because the audit log says so and goes out as `Provenance`.
#[must_use]
pub fn allergy_intolerance(row: &AllergyIntolerance) -> Value {
    let reaction = given(
        json!({
            "manifestation": concepts(system::SNOMED, &row.reaction_codes),
            "description": row.reaction_text,
            "severity": row.severity.map(Coded::code),
        }),
        |mut reaction| {
            // FHIR has no reaction without a manifestation, and nobody coded this one.
            if let Some(parts) = reaction.as_object_mut() {
                parts
                    .entry("manifestation")
                    .or_insert_with(|| json!([{ "text": "Unspecified reaction" }]));
            }
            reaction
        },
    );

    resource(
        "AllergyIntolerance",
        row.id,
        row.updated_at,
        json!({
            "clinicalStatus": concept(system::ALLERGY_CLINICAL, row.clinical_status.code()),
            "type": row.r#type.code(),
            "category": [row.category.code()],
            "criticality": row.criticality.code(),
            "code": {
                "coding": [coding(
                    row.substance_code_system.as_deref().unwrap_or_default(),
                    &row.substance_code,
                )],
                "text": row.substance_display,
            },
            "patient": reference("Patient", row.patient_id),
            "onsetDateTime": row.onset_date,
            "recordedDate": row.recorded_at,
            "note": [{ "text": row.note }],
            "reaction": [reaction],
        }),
    )
}

/// A vaccine that was given, or was not.
///
/// When the registry was told is left out. It is a fact about our message and not about the vaccine.
#[must_use]
pub fn immunization(row: &Immunization) -> Value {
    resource(
        "Immunization",
        row.id,
        row.updated_at,
        json!({
            "status": row.status.code(),
            "statusReason": concept("", &row.refusal_reason_code),
            "vaccineCode": {
                "coding": [coding(system::CVX, &row.cvx_code), coding(system::NDC, &row.ndc_code)],
                "text": row.display,
            },
            "patient": reference("Patient", row.patient_id),
            "encounter": reference("Encounter", row.encounter_id),
            "occurrenceDateTime": date_time(row.administered_at),
            "manufacturer": { "identifier": identifier(system::MVX, &row.mvx_code) },
            "lotNumber": row.lot_number,
            "expirationDate": row.expiration_date,
            "site": concept(system::ACT_SITE, &row.site_code),
            "route": concept(system::ROUTE, &row.route_code),
            "doseQuantity": quantity(row.dose_quantity, &row.dose_unit),
            "performer": [{ "actor": reference("Practitioner", row.administered_by_id) }],
            // FHIR wants to be told which document the date is of.
            "education": [given(row.vis_date, |date| json!({
                "documentType": "Vaccine Information Statement",
                "publicationDate": date,
            }))],
        }),
    )
}

/// A measurement, an answer or a finding.
///
/// FHIR has room for one value. Of a number, a code and a yes or no the first is taken, and words that
/// came with it go into the note. When there are none, the code beside a number does, because it can take the number back.
/// When they say on which side of the number the value is, as "<20" does, or the code of the laboratory says it, the number
/// says so as well. A program reads the number, and nobody has measured 20. When a sign does not go with the number or with
/// the code, the value is not known, and everything that was recorded is in the note.
///
/// Left out are the LOINC code that is kept a second time to search by, and the form that a value was
/// filled in on.
#[must_use]
pub fn observation(row: &Observation) -> Value {
    let (category_system, category) = match row.category {
        ObservationCategory::VitalSigns => (system::OBSERVATION_CATEGORY, "vital-signs"),
        ObservationCategory::Laboratory => (system::OBSERVATION_CATEGORY, "laboratory"),
        ObservationCategory::Imaging => (system::OBSERVATION_CATEGORY, "imaging"),
        ObservationCategory::SocialHistory => (system::OBSERVATION_CATEGORY, "social-history"),
        ObservationCategory::Sdoh => (system::US_CORE_CATEGORY, "sdoh"),
        ObservationCategory::Survey => (system::OBSERVATION_CATEGORY, "survey"),
        ObservationCategory::Exam => (system::OBSERVATION_CATEGORY, "exam"),
        ObservationCategory::Procedure => (system::OBSERVATION_CATEGORY, "procedure"),
        ObservationCategory::Therapy => (system::OBSERVATION_CATEGORY, "therapy"),
        ObservationCategory::Activity => (system::OBSERVATION_CATEGORY, "activity"),
    };
    let words = json!(row.value_text);
    let (kind, value, note) = match (row.measured(), said(&row.value_code), row.value_boolean) {
        (Some(measured), _, _) => {
            if measured.is_unsettled() {
                // A program would take the number for what was measured. FHIR has a word for a value that there should be and
                // that nobody knows. Its own profile for vital signs takes that in place of a number, and no text.
                let reason = concept(system::DATA_ABSENT_REASON, "unknown");
                let unit = row.unit.as_deref().map(unit_in_words);
                let all = format!("{} {}", measured.as_text(), unit.unwrap_or_default());
                ("dataAbsentReason", reason, json!(all.trim_end()))
            } else {
                // The four signs that there are here are the four that FHIR knows.
                let value = compared(measured.number, measured.sign(), &row.unit);
                ("valueQuantity", value, json!(measured.words))
            }
        }
        (_, Some(code), _) => ("valueCodeableConcept", concept("", code), words),
        (_, _, Some(answer)) => ("valueBoolean", json!(answer), words),
        _ => ("valueString", words, Value::Null),
    };

    resource(
        "Observation",
        row.id,
        row.updated_at,
        json!({
            "status": row.status.code(),
            "category": [concept(category_system, category)],
            "code": { "coding": [coding(&row.code_system, &row.code)], "text": row.display },
            "subject": reference("Patient", row.patient_id),
            "encounter": reference("Encounter", row.encounter_id),
            "effectiveDateTime": row.effective_at,
            "issued": row.issued_at,
            "performer": [reference("Practitioner", row.performer_id)],
            kind: value,
            "interpretation": [concept(system::INTERPRETATION, &row.interpretation_code)],
            "note": [{ "text": note }],
            "bodySite": concept(system::SNOMED, &row.body_site_code),
            "referenceRange": [{
                "low": quantity(row.reference_low, &row.unit),
                "high": quantity(row.reference_high, &row.unit),
            }],
        }),
    )
}
