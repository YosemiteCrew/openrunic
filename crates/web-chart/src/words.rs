//! The words for the states of a record. Each state has its own, so a code of the API never ends up on a page.

use openrunic_database::tables::clinical::{
    AllergyCategory, AllergyClinicalStatus, AllergyCriticality, AllergyType, ConditionCategory,
    ConditionClinicalStatus, ConditionVerificationStatus, EncounterClass, EncounterStatus,
    ImmunizationStatus, MedicationRequestStatus, MedicationSource, MedicationStatementStatus,
    ObservationStatus, ReactionSeverity,
};
use openrunic_database::tables::orders::DiagnosticReportStatus;
use openrunic_database::tables::registration::{
    AdministrativeGender, DocumentSource, DocumentStatus, SensitivityClass,
};
use openrunic_database::tables::scheduling::AppointmentStatus;
use openrunic_i18n::{Message, message};
use openrunic_ui::BadgeTone;

pub(crate) fn severity(severity: ReactionSeverity) -> Message {
    match severity {
        ReactionSeverity::Mild => message!("chart.allergySeverity.mild"),
        ReactionSeverity::Moderate => message!("chart.allergySeverity.moderate"),
        ReactionSeverity::Severe => message!("chart.allergySeverity.severe"),
    }
}

/// How dangerous the next reaction could be. It is not how bad the last one was.
pub(crate) fn criticality(criticality: AllergyCriticality) -> Message {
    match criticality {
        AllergyCriticality::Low => message!("chart.criticality.low"),
        AllergyCriticality::High => message!("chart.criticality.high"),
        AllergyCriticality::UnableToAssess => message!("chart.criticality.unableToAssess"),
    }
}

pub(crate) fn allergy_type(kind: AllergyType) -> Message {
    match kind {
        AllergyType::Allergy => message!("chart.allergyType.allergy"),
        AllergyType::Intolerance => message!("chart.allergyType.intolerance"),
    }
}

pub(crate) fn allergy_category(category: AllergyCategory) -> Message {
    match category {
        AllergyCategory::Food => message!("chart.allergyCategory.food"),
        AllergyCategory::Medication => message!("chart.allergyCategory.drug"),
        AllergyCategory::Environment => message!("chart.allergyCategory.environment"),
        AllergyCategory::Biologic => message!("chart.allergyCategory.biologic"),
    }
}

pub(crate) fn allergy_status(status: AllergyClinicalStatus) -> Message {
    match status {
        AllergyClinicalStatus::Active => message!("chart.allergyStatus.active"),
        AllergyClinicalStatus::Inactive => message!("chart.allergyStatus.inactive"),
        AllergyClinicalStatus::Resolved => message!("chart.allergyStatus.resolved"),
    }
}

pub(crate) fn problem_status(status: ConditionClinicalStatus) -> Message {
    match status {
        ConditionClinicalStatus::Active => message!("chart.problemStatus.active"),
        ConditionClinicalStatus::Recurrence => message!("chart.problemStatus.recurrence"),
        ConditionClinicalStatus::Relapse => message!("chart.problemStatus.relapse"),
        ConditionClinicalStatus::Inactive => message!("chart.problemStatus.inactive"),
        ConditionClinicalStatus::Remission => message!("chart.problemStatus.remission"),
        ConditionClinicalStatus::Resolved => message!("chart.problemStatus.resolved"),
    }
}

/// The same in the middle of a sentence.
pub(crate) fn problem_status_inline(status: ConditionClinicalStatus) -> Message {
    match status {
        ConditionClinicalStatus::Active => message!("chart.problemStatus.inline.active"),
        ConditionClinicalStatus::Recurrence => message!("chart.problemStatus.inline.recurrence"),
        ConditionClinicalStatus::Relapse => message!("chart.problemStatus.inline.relapse"),
        ConditionClinicalStatus::Inactive => message!("chart.problemStatus.inline.inactive"),
        ConditionClinicalStatus::Remission => message!("chart.problemStatus.inline.remission"),
        ConditionClinicalStatus::Resolved => message!("chart.problemStatus.inline.resolved"),
    }
}

/// How sure they are.
pub(crate) fn certainty(certainty: ConditionVerificationStatus) -> Message {
    match certainty {
        ConditionVerificationStatus::Unconfirmed => message!("chart.certainty.unconfirmed"),
        ConditionVerificationStatus::Provisional => message!("chart.certainty.provisional"),
        ConditionVerificationStatus::Differential => message!("chart.certainty.differential"),
        ConditionVerificationStatus::Confirmed => message!("chart.certainty.confirmed"),
        ConditionVerificationStatus::Refuted => message!("chart.certainty.refuted"),
        ConditionVerificationStatus::EnteredInError => message!("chart.certainty.enteredInError"),
    }
}

pub(crate) fn problem_category(category: ConditionCategory) -> Message {
    match category {
        ConditionCategory::ProblemListItem => message!("chart.problemCategory.problemList"),
        ConditionCategory::EncounterDiagnosis => message!("chart.problemCategory.visitDiagnosis"),
        ConditionCategory::Surgery => message!("chart.problemCategory.surgery"),
        ConditionCategory::Dental => message!("chart.problemCategory.dental"),
    }
}

pub(crate) fn medicine_status(status: MedicationStatementStatus) -> Message {
    match status {
        MedicationStatementStatus::Active => message!("chart.medicationStatus.active"),
        MedicationStatementStatus::Completed => message!("chart.medicationStatus.completed"),
        MedicationStatementStatus::EnteredInError => {
            message!("chart.medicationStatus.enteredInError")
        }
        MedicationStatementStatus::Intended => message!("chart.medicationStatus.intended"),
        MedicationStatementStatus::Stopped => message!("chart.medicationStatus.stopped"),
        MedicationStatementStatus::OnHold => message!("chart.medicationStatus.onHold"),
        MedicationStatementStatus::NotTaken => message!("chart.medicationStatus.notTaken"),
        MedicationStatementStatus::Unknown => message!("chart.medicationStatus.unknown"),
    }
}

pub(crate) fn medicine_source(source: MedicationSource) -> Message {
    match source {
        MedicationSource::Reported => message!("chart.medicationSource.reported"),
        MedicationSource::Prescribed => message!("chart.medicationSource.prescribed"),
        MedicationSource::Reconciled => message!("chart.medicationSource.reconciled"),
        MedicationSource::Imported => message!("chart.medicationSource.imported"),
    }
}

pub(crate) fn prescription_status(status: MedicationRequestStatus) -> Message {
    match status {
        MedicationRequestStatus::Draft => message!("chart.prescriptionStatus.draft"),
        MedicationRequestStatus::Pended => message!("chart.prescriptionStatus.pended"),
        MedicationRequestStatus::Signed => message!("chart.prescriptionStatus.signed"),
        MedicationRequestStatus::Transmitted => message!("chart.prescriptionStatus.transmitted"),
        MedicationRequestStatus::Active => message!("chart.prescriptionStatus.active"),
        MedicationRequestStatus::OnHold => message!("chart.prescriptionStatus.onHold"),
        MedicationRequestStatus::Cancelled => message!("chart.prescriptionStatus.cancelled"),
        MedicationRequestStatus::Completed => message!("chart.prescriptionStatus.completed"),
        MedicationRequestStatus::Stopped => message!("chart.prescriptionStatus.stopped"),
        MedicationRequestStatus::Error => message!("chart.prescriptionStatus.error"),
    }
}

pub(crate) fn immunisation_status(status: ImmunizationStatus) -> Message {
    match status {
        ImmunizationStatus::Completed => message!("chart.immunisationStatus.given"),
        ImmunizationStatus::NotDone => message!("chart.immunisationStatus.notGiven"),
        ImmunizationStatus::EnteredInError => message!("chart.immunisationStatus.enteredInError"),
    }
}

pub(crate) fn appointment(status: AppointmentStatus) -> Message {
    match status {
        AppointmentStatus::Proposed => message!("chart.appointmentStatus.proposed"),
        AppointmentStatus::Pending => message!("chart.appointmentStatus.pending"),
        AppointmentStatus::Booked => message!("chart.appointmentStatus.booked"),
        AppointmentStatus::Arrived => message!("chart.appointmentStatus.arrived"),
        AppointmentStatus::CheckedIn => message!("chart.appointmentStatus.checkedIn"),
        AppointmentStatus::Roomed => message!("chart.appointmentStatus.roomed"),
        AppointmentStatus::InProgress => message!("chart.appointmentStatus.inProgress"),
        AppointmentStatus::CheckedOut => message!("chart.appointmentStatus.checkedOut"),
        AppointmentStatus::Fulfilled => message!("chart.appointmentStatus.fulfilled"),
        AppointmentStatus::Cancelled => message!("chart.appointmentStatus.cancelled"),
        AppointmentStatus::Noshow => message!("chart.appointmentStatus.noshow"),
        AppointmentStatus::EnteredInError => message!("chart.appointmentStatus.enteredInError"),
    }
}

pub(crate) fn appointment_tone(status: AppointmentStatus) -> BadgeTone {
    match status {
        AppointmentStatus::CheckedOut | AppointmentStatus::Fulfilled => BadgeTone::Success,
        AppointmentStatus::Noshow | AppointmentStatus::EnteredInError => BadgeTone::Danger,
        _ => BadgeTone::Neutral,
    }
}

/// How they met, for a visit that nobody had booked.
pub(crate) fn met(class: EncounterClass) -> Message {
    match class {
        EncounterClass::Ambulatory => message!("chart.visitClass.ambulatory"),
        EncounterClass::Virtual => message!("chart.visitClass.virtual"),
        EncounterClass::Home => message!("chart.visitClass.home"),
        EncounterClass::Field => message!("chart.visitClass.field"),
        EncounterClass::Emergency => message!("chart.visitClass.emergency"),
    }
}

/// What has to be known about a visit that is not simply over.
pub(crate) fn visit(status: EncounterStatus) -> Option<Message> {
    match status {
        EncounterStatus::Completed => None,
        EncounterStatus::Planned => Some(message!("chart.visitStatus.planned")),
        EncounterStatus::InProgress => Some(message!("chart.visitStatus.inProgress")),
        EncounterStatus::OnHold => Some(message!("chart.visitStatus.onHold")),
        EncounterStatus::Cancelled => Some(message!("chart.visitStatus.cancelled")),
        EncounterStatus::EnteredInError => Some(message!("chart.visitStatus.enteredInError")),
    }
}

/// What has to be known about a report that is not final.
pub(crate) fn report(status: DiagnosticReportStatus) -> Option<Message> {
    match status {
        DiagnosticReportStatus::Final => None,
        DiagnosticReportStatus::Registered => Some(message!("chart.resultStatus.registered")),
        DiagnosticReportStatus::Partial => Some(message!("chart.resultStatus.partial")),
        DiagnosticReportStatus::Preliminary => Some(message!("chart.resultStatus.preliminary")),
        DiagnosticReportStatus::Amended => Some(message!("chart.resultStatus.amended")),
        DiagnosticReportStatus::Corrected => Some(message!("chart.resultStatus.corrected")),
        DiagnosticReportStatus::Appended => Some(message!("chart.resultStatus.appended")),
        DiagnosticReportStatus::Cancelled => Some(message!("chart.resultStatus.cancelled")),
        DiagnosticReportStatus::EnteredInError => {
            Some(message!("chart.resultStatus.enteredInError"))
        }
    }
}

/// The same for a single value.
pub(crate) fn observation(status: ObservationStatus) -> Option<Message> {
    match status {
        ObservationStatus::Final => None,
        ObservationStatus::Registered => Some(message!("chart.resultStatus.registered")),
        ObservationStatus::Preliminary => Some(message!("chart.resultStatus.preliminary")),
        ObservationStatus::Amended => Some(message!("chart.resultStatus.amended")),
        ObservationStatus::Corrected => Some(message!("chart.resultStatus.corrected")),
        ObservationStatus::Cancelled => Some(message!("chart.resultStatus.cancelled")),
        ObservationStatus::EnteredInError => Some(message!("chart.resultStatus.enteredInError")),
    }
}

pub(crate) fn sex(sex: AdministrativeGender) -> Message {
    match sex {
        AdministrativeGender::Female => message!("chart.sexAtBirth.inline.female"),
        AdministrativeGender::Male => message!("chart.sexAtBirth.inline.male"),
        AdministrativeGender::Other => message!("chart.sexAtBirth.inline.other"),
        AdministrativeGender::Unknown => message!("chart.sexAtBirth.inline.unknown"),
    }
}

pub(crate) fn sensitivity(class: SensitivityClass) -> Message {
    match class {
        SensitivityClass::Normal => message!("chart.sensitivity.inline.normal"),
        SensitivityClass::Restricted => message!("chart.sensitivity.inline.restricted"),
        SensitivityClass::VeryRestricted => message!("chart.sensitivity.inline.veryRestricted"),
    }
}

pub(crate) fn document_source(source: DocumentSource) -> Message {
    match source {
        DocumentSource::Upload => message!("chart.documentSource.upload"),
        DocumentSource::Scan => message!("chart.documentSource.scan"),
        DocumentSource::Fax => message!("chart.documentSource.fax"),
        DocumentSource::Generated => message!("chart.documentSource.generated"),
        DocumentSource::Portal => message!("chart.documentSource.portal"),
        DocumentSource::Interface => message!("chart.documentSource.interface"),
    }
}

/// What has to be known about a document that is not simply filed here.
pub(crate) fn document(status: DocumentStatus) -> Option<Message> {
    match status {
        DocumentStatus::Filed => None,
        DocumentStatus::Inbox => Some(message!("chart.documentStatus.inbox")),
        DocumentStatus::Superseded => Some(message!("chart.documentStatus.superseded")),
        DocumentStatus::EnteredInError => Some(message!("chart.documentStatus.enteredInError")),
    }
}

/// What kind of document a code of LOINC stands for. Of the thousands there are, these are the ones that come to a
/// practice; any other is shown as its code, which can be looked up.
pub(crate) fn document_kind(code: &str) -> Option<Message> {
    match code {
        "11488-4" => Some(message!("chart.documentKind.consultation")),
        "11502-2" => Some(message!("chart.documentKind.laboratory")),
        "18748-4" => Some(message!("chart.documentKind.imaging")),
        "18842-5" => Some(message!("chart.documentKind.discharge")),
        "42348-3" => Some(message!("chart.documentKind.advanceDirective")),
        "59284-0" => Some(message!("chart.documentKind.consent")),
        "64290-0" => Some(message!("chart.documentKind.insurance")),
        _ => None,
    }
}
