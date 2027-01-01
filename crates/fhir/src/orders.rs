//! What was asked for elsewhere, and what came back.

use openrunic_database::tables::orders::{
    DiagnosticReport, ImagingStudy, ResultObservation, ServiceRequest, ServiceRequestCategory,
    Specimen,
};
use serde_json::{Value, json};

use crate::{
    code::Coded,
    element::{
        coding, concept, concepts, extension, identifier, newest, quantity, reference, resource,
        typed_identifier,
    },
    system,
};

/// An order.
///
/// Left out are the answers to the questions the lab asks with it, which belong in a
/// `QuestionnaireResponse`, and how the order travelled to the lab.
#[must_use]
pub fn service_request(row: &ServiceRequest) -> Value {
    let category = match row.category {
        ServiceRequestCategory::Lab => "lab",
        ServiceRequestCategory::Imaging => "imaging",
        ServiceRequestCategory::Procedure => "procedure",
        ServiceRequestCategory::Referral => "referral",
        ServiceRequestCategory::Therapy => "therapy",
    };

    resource(
        "ServiceRequest",
        row.id,
        row.updated_at,
        json!({
            "extension": [
                extension(system::extension::LOCAL_STATUS, "valueCode", row.status.unsaid()),
                extension(system::extension::SPECIMEN_TYPE, "valueCode", &row.specimen_type_code),
            ],
            "status": row.status.code(),
            "intent": row.intent.code(),
            "category": [concept(system::LOCAL_SERVICE_CATEGORY, category)],
            "priority": row.priority.code(),
            "code": { "coding": [coding(&row.code_system, &row.code)], "text": row.display },
            "requisition": identifier(system::REQUISITION, &row.requisition_number),
            "subject": reference("Patient", row.patient_id),
            "encounter": reference("Encounter", row.encounter_id),
            "occurrenceDateTime": row.scheduled_for,
            "authoredOn": row.requested_at,
            "requester": reference("Practitioner", row.ordered_by_id),
            "performer": [{ "display": row.performing_lab_name }],
            "reasonCode": concepts(system::ICD_10_CM, &row.reason_codes),
            "note": [{ "text": row.note }],
        }),
    )
}

/// A sample, from the moment it was taken until it was received or refused.
#[must_use]
pub fn specimen(row: &Specimen) -> Value {
    resource(
        "Specimen",
        row.id,
        row.updated_at,
        json!({
            "accessionIdentifier": identifier(system::ACCESSION, &row.accession_number),
            "status": row.status.code(),
            "type": {
                "coding": [coding(system::SNOMED, &row.type_code)],
                "text": row.type_display,
            },
            "subject": reference("Patient", row.patient_id),
            "receivedTime": row.received_at,
            "request": [reference("ServiceRequest", row.service_request_id)],
            "collection": {
                "collector": reference("Practitioner", row.collected_by_id),
                "collectedDateTime": row.collected_at,
                "quantity": quantity(row.volume_value, &row.volume_unit),
                "method": concept(system::SNOMED, &row.collection_method_code),
                "bodySite": concept(system::SNOMED, &row.body_site_code),
            },
            "container": [{ "type": { "text": row.container_type } }],
            "condition": [{ "text": row.rejection_reason }],
            "note": [{ "text": row.note }],
        }),
    )
}

/// What a lab or an imaging centre reported, with the results in it and the studies it is about.
///
/// Left out are where the original message or document is stored, and who went through the report and
/// when, which is the inbox's to say.
#[must_use]
pub fn diagnostic_report(
    row: &DiagnosticReport,
    results: &[ResultObservation],
    studies: &[ImagingStudy],
) -> Value {
    let category = match row.category {
        ServiceRequestCategory::Lab => coding(system::DIAGNOSTIC_SERVICE, "LAB"),
        ServiceRequestCategory::Imaging => coding(system::DIAGNOSTIC_SERVICE, "RAD"),
        ServiceRequestCategory::Procedure => coding(system::LOCAL_REPORT_CATEGORY, "procedure"),
        ServiceRequestCategory::Referral => coding(system::LOCAL_REPORT_CATEGORY, "referral"),
        ServiceRequestCategory::Therapy => coding(system::LOCAL_REPORT_CATEGORY, "therapy"),
    };
    let results_of = |result: &ResultObservation| reference("Observation", result.id);
    let study_of = |study: &ImagingStudy| reference("ImagingStudy", study.id);

    resource(
        "DiagnosticReport",
        row.id,
        newest(
            row.updated_at,
            results
                .iter()
                .map(|result| result.updated_at)
                .chain(studies.iter().map(|study| study.updated_at)),
        ),
        json!({
            "extension": [
                extension(system::extension::ABNORMAL_FLAG, "valueCode", row.flag(results)),
                extension(system::extension::REVIEW_NOTE, "valueString", &row.review_note),
            ],
            "status": row.status.code(),
            "category": [{ "coding": [category] }],
            "code": { "coding": [coding(&row.code_system, &row.code)], "text": row.display },
            "subject": reference("Patient", row.patient_id),
            "encounter": reference("Encounter", row.encounter_id),
            "basedOn": [reference("ServiceRequest", row.service_request_id)],
            "effectiveDateTime": row.effective_at,
            "issued": row.issued_at,
            "performer": [{ "display": row.performing_lab_name }],
            "specimen": [reference("Specimen", row.specimen_id)],
            "result": results.iter().map(results_of).collect::<Vec<_>>(),
            "imagingStudy": studies.iter().map(study_of).collect::<Vec<_>>(),
            "conclusion": row.narrative,
        }),
    )
}

/// That there are pictures, and where to find them.
///
/// The report about them is left out, because the report names its studies.
#[must_use]
pub fn imaging_study(row: &ImagingStudy) -> Value {
    let uid = Some(&row.study_instance_uid).filter(|uid| !uid.is_empty());
    let modalities = row.modalities.iter();

    resource(
        "ImagingStudy",
        row.id,
        row.updated_at,
        json!({
            "identifier": [
                identifier(system::DICOM_UID, uid.map(|uid| format!("urn:oid:{uid}"))),
                // Whoever made the pictures gave out this number, and we do not know under what name.
                typed_identifier("ACSN", "", &row.accession_number),
            ],
            "status": row.status.code(),
            "modality": modalities
                .map(|modality| coding(system::DICOM_MODALITY, modality))
                .collect::<Vec<_>>(),
            "subject": reference("Patient", row.patient_id),
            "encounter": reference("Encounter", row.encounter_id),
            "started": row.started_at,
            "basedOn": [reference("ServiceRequest", row.service_request_id)],
            "numberOfSeries": row.number_of_series,
            "numberOfInstances": row.number_of_instances,
            "endpoint": [{ "display": row.retrieve_url }],
            "description": row.description,
        }),
    )
}
