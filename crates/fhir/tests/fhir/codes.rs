//! The codes, against the lists they are from.
//!
//! The lists are copied from the standard and not from our own tables. FHIR lets nobody add to them,
//! and a server that made one up sends resources that others refuse to read.

use std::fmt::Debug;

use openrunic_database::tables::{
    care, clinical, financial, inbox, orders, registration, scheduling,
};
use openrunic_fhir::Coded;

/// Every code of ours is on FHIR's list, and what several of our values share is said beside the code.
///
/// `unsaid` are the ones that a code by itself would lose.
fn check<Value: Coded + Debug>(allowed: &str, unsaid: &[Value]) {
    let allowed: Vec<_> = allowed.split('|').collect();
    for value in Value::ALL {
        assert!(
            allowed.contains(&value.code()),
            "{value:?} is sent as {}, which FHIR does not have",
            value.code()
        );
        assert_eq!(
            value.unsaid(),
            unsaid.contains(value).then_some(*value),
            "{value:?}"
        );
        assert!(Value::with_code(value.code()).any(|found| found == *value));
    }
    assert!(Value::with_code("no-such-code").next().is_none());
}

#[test]
fn every_status_is_on_its_list() {
    use clinical::MedicationRequestStatus as Prescription;
    use financial::ClaimStatus as Claim;
    use orders::ServiceRequestStatus as Order;
    use scheduling::AppointmentStatus as Appointment;

    check::<clinical::AllergyClinicalStatus>("active|inactive|resolved", &[]);
    check(
        "proposed|pending|booked|arrived|fulfilled|cancelled|noshow|entered-in-error|checked-in|\
         waitlist",
        &[
            Appointment::Roomed,
            Appointment::InProgress,
            Appointment::CheckedOut,
        ],
    );
    check::<care::CarePlanStatus>(
        "draft|active|on-hold|revoked|completed|entered-in-error|unknown",
        &[],
    );
    check::<care::CareTeamStatus>("proposed|active|suspended|inactive|entered-in-error", &[]);
    check(
        "active|cancelled|draft|entered-in-error",
        &[
            Claim::Scrubbed,
            Claim::Acknowledged,
            Claim::Rejected,
            Claim::Denied,
            Claim::Paid,
            Claim::Partial,
            Claim::Rebilled,
        ],
    );
    check::<clinical::ConditionClinicalStatus>(
        "active|recurrence|relapse|inactive|remission|resolved",
        &[],
    );
    check::<clinical::ConditionVerificationStatus>(
        "unconfirmed|provisional|differential|confirmed|refuted|entered-in-error",
        &[],
    );
    check::<registration::CoverageStatus>("active|cancelled|draft|entered-in-error", &[]);
    check::<care::DeviceStatus>("active|inactive|entered-in-error|unknown", &[]);
    check::<orders::DiagnosticReportStatus>(
        "registered|partial|preliminary|final|amended|corrected|appended|cancelled|\
         entered-in-error|unknown",
        &[],
    );
    check(
        "current|superseded|entered-in-error",
        &[registration::DocumentStatus::Filed],
    );
    check::<clinical::EncounterStatus>(
        "planned|arrived|triaged|in-progress|onleave|finished|cancelled|entered-in-error|unknown",
        &[],
    );
    check::<care::GoalAchievementStatus>(
        "in-progress|improving|worsening|no-change|achieved|sustaining|not-achieved|no-progress|\
         not-attainable",
        &[],
    );
    check::<care::GoalLifecycleStatus>(
        "proposed|planned|accepted|active|on-hold|completed|cancelled|entered-in-error|rejected",
        &[],
    );
    check::<orders::ImagingStudyStatus>(
        "registered|available|cancelled|entered-in-error|unknown",
        &[],
    );
    check::<clinical::ImmunizationStatus>("completed|entered-in-error|not-done", &[]);
    check(
        "active|on-hold|cancelled|completed|entered-in-error|stopped|draft|unknown",
        &[
            Prescription::Pended,
            Prescription::Signed,
            Prescription::Transmitted,
        ],
    );
    check::<clinical::MedicationStatementStatus>(
        "active|completed|entered-in-error|intended|stopped|on-hold|unknown|not-taken",
        &[],
    );
    check::<clinical::ObservationStatus>(
        "registered|preliminary|final|amended|corrected|cancelled|entered-in-error|unknown",
        &[],
    );
    check::<clinical::ProcedureStatus>(
        "preparation|in-progress|not-done|on-hold|stopped|completed|entered-in-error|unknown",
        &[],
    );
    check(
        "draft|active|on-hold|revoked|completed|entered-in-error|unknown",
        &[
            Order::Pended,
            Order::Transmitted,
            Order::InProgress,
            Order::Resulted,
        ],
    );
    check::<orders::SpecimenStatus>("available|unavailable|unsatisfactory|entered-in-error", &[]);
    check(
        "draft|requested|received|accepted|rejected|ready|cancelled|in-progress|on-hold|failed|\
         completed|entered-in-error",
        &[inbox::TaskStatus::Expired],
    );
}

#[test]
fn every_other_code_is_on_its_list() {
    let intents =
        "proposal|plan|order|original-order|reflex-order|filler-order|instance-order|option";
    let priorities = "routine|urgent|asap|stat";

    check::<registration::AdministrativeGender>("male|female|other|unknown", &[]);
    check::<clinical::AllergyCategory>("food|medication|environment|biologic", &[]);
    check::<clinical::AllergyCriticality>("low|high|unable-to-assess", &[]);
    check::<clinical::AllergyType>("allergy|intolerance", &[]);
    check::<care::CarePlanIntent>("proposal|plan|order|option", &[]);
    check::<clinical::EncounterClass>("AMB|EMER|FLD|HH|IMP|ACUTE|NONAC|OBSENC|PRENC|SS|VR", &[]);
    check::<care::GoalPriority>("high-priority|medium-priority|low-priority", &[]);
    check::<clinical::MedicationRequestIntent>(intents, &[]);
    check::<orders::ServiceRequestIntent>(&format!("{intents}|directive"), &[]);
    check::<orders::OrderPriority>(priorities, &[]);
    check(priorities, &[inbox::TaskPriority::Low]);
    check::<clinical::ReactionSeverity>("mild|moderate|severe", &[]);
    check::<registration::SensitivityClass>("U|L|M|N|R|V", &[]);
}
