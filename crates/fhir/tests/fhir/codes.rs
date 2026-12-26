//! The codes, against the lists they are from.
//!
//! The lists are copied from the standard and not from our own tables. FHIR lets nobody add to them,
//! and a server that made one up sends resources that others refuse to read.

use std::fmt::Debug;

use openrunic_database::tables::{
    care, clinical, financial, inbox, orders, registration, scheduling,
};
use openrunic_fhir::Coded;
use serde_json::json;

/// Every value goes by the word it is kept as, which FHIR has on its list.
fn check<Value: Coded + Debug>(allowed: &str) {
    check_renamed::<Value>(allowed, &[], &[]);
}

/// The same for a list where FHIR has other words for some of our values, which `renamed` names.
///
/// `unsaid` are the values that a code by itself would lose, because it stands for another one first.
fn check_renamed<Value: Coded + Debug>(allowed: &str, renamed: &[(Value, &str)], unsaid: &[Value]) {
    let allowed: Vec<_> = allowed.split('|').collect();
    for value in Value::ALL {
        let kept = json!(value)
            .as_str()
            .unwrap()
            .to_lowercase()
            .replace('_', "-");
        let expected = renamed
            .iter()
            .find(|(other, _)| other == value)
            .map_or(kept.as_str(), |(_, code)| *code);
        assert_eq!(value.code(), expected, "{value:?}");
        assert!(
            allowed.contains(&expected),
            "{value:?} is sent as {expected}, which FHIR does not have"
        );
        assert_eq!(
            value.unsaid(),
            unsaid.contains(value).then_some(*value),
            "{value:?}"
        );
        assert!(Value::with_code(expected).any(|found| found == *value));
    }
    assert!(Value::with_code("no-such-code").next().is_none());
}

#[test]
fn every_status_is_on_its_list() {
    use clinical::{EncounterStatus as Visit, MedicationRequestStatus as Prescription};
    use financial::ClaimStatus as Claim;
    use inbox::TaskStatus as Task;
    use orders::ServiceRequestStatus as Order;
    use registration::DocumentStatus as Document;
    use scheduling::AppointmentStatus as Appointment;

    check::<clinical::AllergyClinicalStatus>("active|inactive|resolved");
    check_renamed(
        "proposed|pending|booked|arrived|fulfilled|cancelled|noshow|entered-in-error|checked-in|\
         waitlist",
        &[
            (Appointment::Roomed, "checked-in"),
            (Appointment::InProgress, "checked-in"),
            (Appointment::CheckedOut, "fulfilled"),
        ],
        &[
            Appointment::Roomed,
            Appointment::InProgress,
            Appointment::CheckedOut,
        ],
    );
    check::<care::CarePlanStatus>(
        "draft|active|on-hold|revoked|completed|entered-in-error|unknown",
    );
    check::<care::CareTeamStatus>("proposed|active|suspended|inactive|entered-in-error");
    check_renamed(
        "active|cancelled|draft|entered-in-error",
        &[
            (Claim::Scrubbed, "draft"),
            (Claim::Submitted, "active"),
            (Claim::Acknowledged, "active"),
            (Claim::Rejected, "active"),
            (Claim::Denied, "active"),
            (Claim::Paid, "active"),
            (Claim::Partial, "active"),
            (Claim::Rebilled, "active"),
            (Claim::Void, "cancelled"),
        ],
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
    );
    check::<clinical::ConditionVerificationStatus>(
        "unconfirmed|provisional|differential|confirmed|refuted|entered-in-error",
    );
    check::<registration::CoverageStatus>("active|cancelled|draft|entered-in-error");
    check::<care::DeviceStatus>("active|inactive|entered-in-error|unknown");
    check::<orders::DiagnosticReportStatus>(
        "registered|partial|preliminary|final|amended|corrected|appended|cancelled|\
         entered-in-error|unknown",
    );
    check_renamed(
        "current|superseded|entered-in-error",
        &[(Document::Inbox, "current"), (Document::Filed, "current")],
        &[Document::Filed],
    );
    check_renamed(
        "planned|arrived|triaged|in-progress|onleave|finished|cancelled|entered-in-error|unknown",
        &[(Visit::OnHold, "onleave"), (Visit::Completed, "finished")],
        &[],
    );
    check::<care::GoalAchievementStatus>(
        "in-progress|improving|worsening|no-change|achieved|sustaining|not-achieved|no-progress|\
         not-attainable",
    );
    check::<care::GoalLifecycleStatus>(
        "proposed|planned|accepted|active|on-hold|completed|cancelled|entered-in-error|rejected",
    );
    check::<orders::ImagingStudyStatus>("registered|available|cancelled|entered-in-error|unknown");
    check::<clinical::ImmunizationStatus>("completed|entered-in-error|not-done");
    check_renamed(
        "active|on-hold|cancelled|completed|entered-in-error|stopped|draft|unknown",
        &[
            (Prescription::Pended, "draft"),
            (Prescription::Signed, "active"),
            (Prescription::Transmitted, "active"),
            (Prescription::Error, "entered-in-error"),
        ],
        &[
            Prescription::Pended,
            Prescription::Signed,
            Prescription::Transmitted,
        ],
    );
    check::<clinical::MedicationStatementStatus>(
        "active|completed|entered-in-error|intended|stopped|on-hold|unknown|not-taken",
    );
    check::<clinical::ObservationStatus>(
        "registered|preliminary|final|amended|corrected|cancelled|entered-in-error|unknown",
    );
    check::<clinical::ProcedureStatus>(
        "preparation|in-progress|not-done|on-hold|stopped|completed|entered-in-error|unknown",
    );
    check_renamed(
        "draft|active|on-hold|revoked|completed|entered-in-error|unknown",
        &[
            (Order::Pended, "draft"),
            (Order::Signed, "active"),
            (Order::Transmitted, "active"),
            (Order::InProgress, "active"),
            (Order::Resulted, "completed"),
            (Order::Cancelled, "revoked"),
        ],
        &[
            Order::Pended,
            Order::Transmitted,
            Order::InProgress,
            Order::Resulted,
        ],
    );
    check::<orders::SpecimenStatus>("available|unavailable|unsatisfactory|entered-in-error");
    check_renamed(
        "draft|requested|received|accepted|rejected|ready|cancelled|in-progress|on-hold|failed|\
         completed|entered-in-error",
        &[
            (Task::Open, "ready"),
            (Task::Done, "completed"),
            (Task::Expired, "cancelled"),
        ],
        &[Task::Expired],
    );
}

#[test]
fn every_other_code_is_on_its_list() {
    use clinical::{EncounterClass as Visit, MedicationRequestIntent as Prescription};
    use inbox::TaskPriority as Task;
    use registration::SensitivityClass as Chart;

    let intents =
        "proposal|plan|order|original-order|reflex-order|filler-order|instance-order|option";
    let priorities = "routine|urgent|asap|stat";

    check::<registration::AdministrativeGender>("male|female|other|unknown");
    check::<clinical::AllergyCategory>("food|medication|environment|biologic");
    check::<clinical::AllergyCriticality>("low|high|unable-to-assess");
    check::<clinical::AllergyType>("allergy|intolerance");
    check::<care::CarePlanIntent>("proposal|plan|order|option");
    check_renamed(
        "AMB|EMER|FLD|HH|IMP|ACUTE|NONAC|OBSENC|PRENC|SS|VR",
        &[
            (Visit::Ambulatory, "AMB"),
            (Visit::Virtual, "VR"),
            (Visit::Home, "HH"),
            (Visit::Field, "FLD"),
            (Visit::Emergency, "EMER"),
        ],
        &[],
    );
    check_renamed(
        "high-priority|medium-priority|low-priority",
        &[
            (care::GoalPriority::High, "high-priority"),
            (care::GoalPriority::Medium, "medium-priority"),
            (care::GoalPriority::Low, "low-priority"),
        ],
        &[],
    );
    check_renamed(intents, &[(Prescription::Refill, "filler-order")], &[]);
    check::<orders::ServiceRequestIntent>(&format!("{intents}|directive"));
    check::<orders::OrderPriority>(priorities);
    check_renamed(
        priorities,
        &[
            (Task::Normal, "routine"),
            (Task::Low, "routine"),
            (Task::High, "urgent"),
            (Task::Urgent, "stat"),
        ],
        &[Task::Low],
    );
    check::<clinical::ReactionSeverity>("mild|moderate|severe");
    check_renamed(
        "U|L|M|N|R|V",
        &[
            (Chart::Normal, "N"),
            (Chart::Restricted, "R"),
            (Chart::VeryRestricted, "V"),
        ],
        &[],
    );
}
