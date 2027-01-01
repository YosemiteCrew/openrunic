//! What was asked for elsewhere, and what came back.

use std::cmp::Ordering;

use openrunic_schema::{Instant, Measured};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::clinical::ObservationStatus;

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OrderPriority {
    Routine,
    Urgent,
    Asap,
    Stat,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ServiceRequestCategory {
    Lab,
    Imaging,
    Procedure,
    Referral,
    Therapy,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ServiceRequestStatus {
    Draft,
    Pended,
    Signed,
    Transmitted,
    InProgress,
    Resulted,
    Completed,
    Cancelled,
    EnteredInError,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ServiceRequestIntent {
    Proposal,
    Plan,
    Order,
    OriginalOrder,
    ReflexOrder,
}

/// An order: lab, imaging, procedure, referral or therapy, one table.
///
/// Indexes that are there for a reason:
///
/// - `tenantId, status, requestedAt`: the pended-orders tray and the outstanding-orders report.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceRequest {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub patient_id: Uuid,
    pub encounter_id: Option<Uuid>,
    pub ordered_by_id: Uuid,
    pub category: ServiceRequestCategory,
    pub status: ServiceRequestStatus,
    pub intent: ServiceRequestIntent,
    pub priority: OrderPriority,
    /// Orderable code from the tenant's compendium (LOINC, CPT, local). Coded.
    pub code: String,
    pub code_system: String,
    pub display: String,
    pub specimen_type_code: Option<String>,
    /// ICD-10-CM codes justifying medical necessity; repeating by definition.
    #[serde(deserialize_with = "super::list")]
    pub reason_codes: Vec<String>,
    /// Ask-at-order-entry answers, keyed by the compendium item's question ids.
    pub aoe_answers: Option<Value>,
    pub note: Option<String>,
    pub requisition_number: Option<String>,
    pub performing_lab_name: Option<String>,
    /// Opaque reference returned by the labs adapter. Never PHI.
    pub lab_ref: Option<String>,
    pub requested_at: Instant,
    pub scheduled_for: Option<Instant>,
    pub transmitted_at: Option<Instant>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SpecimenStatus {
    Available,
    Unavailable,
    Unsatisfactory,
    EnteredInError,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Specimen {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub patient_id: Uuid,
    pub service_request_id: Option<Uuid>,
    pub collected_at: Option<Instant>,
    pub collected_by_id: Option<Uuid>,
    pub received_at: Option<Instant>,
    pub status: SpecimenStatus,
    pub accession_number: Option<String>,
    /// SNOMED CT specimen type. Coded.
    pub type_code: String,
    pub type_display: String,
    pub collection_method_code: Option<String>,
    pub body_site_code: Option<String>,
    pub container_type: Option<String>,
    pub volume_value: Option<f64>,
    pub volume_unit: Option<String>,
    pub rejection_reason: Option<String>,
    pub note: Option<String>,
}

/// Report-level and result-level triage flag. This is a product concept with
/// three closed values, not the HL7 ObservationInterpretation value set, which
/// stays a coded string in `interpretationCode`.
#[derive(
    Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, Ord, PartialEq, PartialOrd, Serialize,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AbnormalFlag {
    Normal,
    Abnormal,
    Critical,
}

impl AbnormalFlag {
    /// The codes with which a laboratory says that a value is as far from normal as this. `HU` and `LU` are far from it and
    /// not critical yet, and `H>` and `L<` are what they were called before.
    #[must_use]
    pub const fn codes(self) -> &'static [&'static str] {
        match self {
            Self::Normal => &["N"],
            Self::Abnormal => &["A", "H", "HU", "H>", "L", "LU", "L<"],
            Self::Critical => &["AA", "HH", "LL"],
        }
    }

    /// How far from normal a value is by the code of the laboratory. `None` when the code says something else: that the value
    /// has risen, or that it is off the scale. Another program can have sent it with blanks around it.
    #[must_use]
    pub fn by_code(code: &str) -> Option<Self> {
        let mut flags = [Self::Normal, Self::Abnormal, Self::Critical].into_iter();
        flags.find(|flag| flag.codes().contains(&code.trim()))
    }

    /// How far from normal a value is by this flag of it, by the code of the laboratory and by where it is, compared with its
    /// limits. The furthest of them counts, and there is no answer when none of them says anything.
    ///
    /// A flag of normal says nothing. It is also what stands there when the laboratory has sent none.
    #[must_use]
    pub fn judged(self, code: Option<&str>, place: Option<Ordering>) -> Option<Self> {
        let by_flag = Some(self).filter(|flag| *flag != Self::Normal);
        let by_limits = place.map(|place| {
            if place.is_eq() {
                Self::Normal
            } else {
                Self::Abnormal
            }
        });
        by_flag.max(code.and_then(Self::by_code)).max(by_limits)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DiagnosticReportStatus {
    Registered,
    Partial,
    Preliminary,
    Final,
    Amended,
    Corrected,
    Appended,
    Cancelled,
    EnteredInError,
}

/// A result report from a lab or imaging centre. Its discrete values live in
/// ResultObservation rows.
///
/// Indexes that are there for a reason:
///
/// - `tenantId, patientId, issuedAt`: results by patient and date, plus the unreviewed-results
///   sign-off queue.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticReport {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub patient_id: Uuid,
    pub encounter_id: Option<Uuid>,
    pub service_request_id: Option<Uuid>,
    pub specimen_id: Option<Uuid>,
    pub effective_at: Option<Instant>,
    pub issued_at: Instant,
    pub reviewed_by_id: Option<Uuid>,
    pub reviewed_at: Option<Instant>,
    pub status: DiagnosticReportStatus,
    pub category: ServiceRequestCategory,
    /// LOINC panel code. Coded.
    pub code: String,
    pub code_system: String,
    pub display: String,
    pub performing_lab_name: Option<String>,
    pub abnormal_flag: AbnormalFlag,
    /// What the laboratory wrote.
    pub narrative: Option<String>,
    /// What whoever signed it off wrote about it. What was signed before there was this column has it at the end of
    /// `narrative`.
    pub review_note: Option<String>,
    /// Object-storage key for the original HL7 or PDF payload.
    pub raw_storage_key: Option<String>,
}

impl DiagnosticReport {
    /// How far from normal it is: what the laboratory says about all of it, or about one of these values of it when that is
    /// further away. A laboratory can mark a value and say nothing about the report.
    #[must_use]
    pub fn flag<'a>(
        &self,
        values: impl IntoIterator<Item = &'a ResultObservation>,
    ) -> AbnormalFlag {
        let distances = values.into_iter().filter_map(ResultObservation::distance);
        distances.fold(self.abnormal_flag, Ord::max)
    }
}

/// One discrete analyte within a DiagnosticReport.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultObservation {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub diagnostic_report_id: Uuid,
    pub patient_id: Uuid,
    pub effective_at: Instant,
    pub abnormal_flag: AbnormalFlag,
    pub interpretation_code: Option<String>,
    pub status: ObservationStatus,
    pub sequence: i32,
    pub loinc_code: Option<String>,
    pub code: String,
    pub code_system: String,
    pub display: String,
    pub value_number: Option<f64>,
    pub value_text: Option<String>,
    pub value_code: Option<String>,
    pub unit: Option<String>,
    pub reference_low: Option<f64>,
    pub reference_high: Option<f64>,
    pub reference_range_text: Option<String>,
}

impl ResultObservation {
    /// The states of one that says nothing about the patient: nothing was measured, or it was a mistake.
    pub const TAKEN_BACK: [ObservationStatus; 2] = [
        ObservationStatus::Cancelled,
        ObservationStatus::EnteredInError,
    ];

    /// The number with everything that can say something else than it: the words, or else what came out as a code, the unit,
    /// and how the laboratory reads it. `None` when there is no number.
    #[must_use]
    pub fn measured(&self) -> Option<Measured<'_>> {
        Some(Measured {
            number: self.value_number?,
            words: self.value_text.as_deref().or(self.value_code.as_deref()),
            unit: self.unit.as_deref(),
            code: self.interpretation_code.as_deref(),
        })
    }

    /// Where it is, compared with its limits, when that can be told.
    #[must_use]
    pub fn place(&self) -> Option<Ordering> {
        let limits = (self.reference_low, self.reference_high);
        self.measured()?.place(limits)
    }

    /// How far from normal it is, when anything says that. What was taken back is not far from anything.
    #[must_use]
    pub fn distance(&self) -> Option<AbnormalFlag> {
        if Self::TAKEN_BACK.contains(&self.status) {
            return None;
        }
        self.abnormal_flag
            .judged(self.interpretation_code.as_deref(), self.place())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ImagingStudyStatus {
    /// Ordered and expected, but nothing has arrived from the modality yet.
    Registered,
    Available,
    /// Withdrawn: the study should not be in this chart. Kept, not deleted, so
    /// the report that cited it does not point at nothing.
    EnteredInError,
}

/// An imaging study: the record that pictures exist, and where to find them.
///
/// openrunic is not a PACS and this table is the boundary that says so. IT
/// HOLDS NO PIXEL DATA and has no column that could. A DICOM study is gigabytes
/// of images with their own storage, their own retention rules and their own
/// viewer; an EMR's job is to know a study happened, tie it to the order that
/// asked for it and the chart it belongs to, and be able to point a viewer at
/// it. Storing the images here would duplicate a system that already exists and
/// do it worse.
///
/// "accessionNumber" is the identifier that makes this work at all. It is what
/// the order, the modality worklist and the PACS all carry, so it is how a
/// study coming back from a scanner is reconciled with the order that asked for
/// it. A study that arrives without one cannot be attached to anything and has
/// to be matched by a human.
///
/// Indexes that are there for a reason:
///
/// - `tenantId, studyInstanceUid` (unique): a study instance UID identifies one study. Two rows
///   claiming the same one is a study with two records that can disagree about which order it
///   answers.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImagingStudy {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub patient_id: Uuid,
    pub encounter_id: Option<Uuid>,
    /// The order that asked for it, when there was one. Null for an outside study.
    pub service_request_id: Option<Uuid>,
    /// The radiologist's report, once it exists.
    pub diagnostic_report_id: Option<Uuid>,
    /// DICOM Study Instance UID (0020,000D). Globally unique by the standard.
    pub study_instance_uid: String,
    /// Shared by the order, the worklist and the PACS. How a study is reconciled.
    pub accession_number: Option<String>,
    /// DICOM modality codes present in the study: CT, MR, US, CR, DX, and so on.
    #[serde(deserialize_with = "super::list")]
    pub modalities: Vec<String>,
    pub description: Option<String>,
    pub status: ImagingStudyStatus,
    pub started_at: Instant,
    pub number_of_series: i32,
    pub number_of_instances: i32,
    /// Where a viewer retrieves the study, normally a DICOMweb WADO-RS study URL.
    /// Null when the deployment's viewer resolves studies by UID on its own.
    pub retrieve_url: Option<String>,
}

/// Where a referral has got to. The loop is not closed until a report comes back.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReferralStatus {
    Draft,
    Sent,
    Accepted,
    Declined,
    Scheduled,
    Seen,
    Completed,
    Cancelled,
    EnteredInError,
}

/// How soon the referral needs to happen. Drives the outstanding-referrals tray.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, JsonSchema, PartialEq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReferralPriority {
    Routine,
    Urgent,
    Asap,
}

/// A referral out to another clinician, and the loop it has to close.
///
/// The defining failure of referral management is not sending one - it is never
/// finding out what happened. A patient is referred, and the practice that
/// referred them has no idea whether they were seen, whether the specialist
/// declined, or whether a report came back and went unread. That gap is where
/// diagnoses are lost, and it is the reason this model carries four separate
/// timestamps rather than one status: sent, scheduled, seen, and report
/// received. Each is a distinct fact about the world, and collapsing them into
/// a status would make "we sent it" indistinguishable from "they went".
///
/// The receiving side is free text plus an optional NPI rather than a relation.
/// The practice being referred to is almost never in this practice's own
/// directory, and requiring it to be would mean either refusing the referral or
/// inventing a directory entry for a clinic nobody here has a relationship with.
///
/// Indexes that are there for a reason:
///
/// - `tenantId, status, sentAt`: the outstanding-referrals tray: what has been sent and not yet
///   closed.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Referral {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub patient_id: Uuid,
    pub encounter_id: Option<Uuid>,
    /// The clinician making the referral, who owns the loop until it closes.
    pub referred_by_id: Uuid,
    pub status: ReferralStatus,
    pub priority: ReferralPriority,
    /// The specialty being referred to, as a code from the tenant's own list.
    pub specialty_code: String,
    pub specialty_display: String,
    /// Who it is going to. Free text because the receiving practice is almost
    /// never in this practice's directory; the NPI is there when it is known.
    pub receiving_practice: String,
    pub receiving_npi: Option<String>,
    pub receiving_phone: Option<String>,
    /// ICD-10-CM codes justifying the referral; repeating by definition.
    #[serde(deserialize_with = "super::list")]
    pub reason_codes: Vec<String>,
    pub reason_text: Option<String>,
    pub note: Option<String>,
    /// Set once the practice has an authorisation, so the tray can show what is
    /// waiting on one. The 278 exchange that produces it lives elsewhere.
    pub authorisation_number: Option<String>,
    /// The four facts the loop is made of. Each is separately unknown, and a
    /// status alone cannot say which of them is missing.
    pub sent_at: Option<Instant>,
    pub scheduled_for: Option<Instant>,
    pub seen_at: Option<Instant>,
    pub report_received_at: Option<Instant>,
    /// The report itself, once it arrives and is filed.
    pub report_document_id: Option<Uuid>,
    /// Why the receiving practice declined, when they did.
    pub declined_reason: Option<String>,
}
