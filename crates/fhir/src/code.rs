//! The codes FHIR has for the values we keep.

use openrunic_database::tables::{
    care::{
        CarePlanIntent, CarePlanStatus, CareTeamStatus, DeviceStatus, GoalAchievementStatus,
        GoalLifecycleStatus, GoalPriority,
    },
    clinical::{
        AllergyCategory, AllergyClinicalStatus, AllergyCriticality, AllergyType,
        ConditionClinicalStatus, ConditionVerificationStatus, EncounterClass, EncounterStatus,
        ImmunizationStatus, MedicationRequestIntent, MedicationRequestStatus,
        MedicationStatementStatus, ObservationStatus, ProcedureStatus, ReactionSeverity,
    },
    financial::ClaimStatus,
    forms::{FormStatus, FormSubmissionStatus},
    inbox::{TaskPriority, TaskStatus},
    orders::{
        DiagnosticReportStatus, ImagingStudyStatus, OrderPriority, ServiceRequestIntent,
        ServiceRequestStatus, SpecimenStatus,
    },
    registration::{AdministrativeGender, CoverageStatus, DocumentStatus, SensitivityClass},
    scheduling::AppointmentStatus,
};
use serde::Serialize;

/// A value we keep that FHIR has a code for.
///
/// Some of our lists say more than FHIR's. Somebody who is in a room has checked in, and FHIR has a
/// code for the second and not for the first. So several of our values can have one code, and a
/// resource then also says which of them it was.
pub trait Coded: Copy + PartialEq + Serialize + 'static {
    /// Every value. Of several with one code, the first is what the code means by itself.
    const ALL: &'static [Self];

    /// The code FHIR has for it.
    fn code(self) -> &'static str;

    /// Every value with this code, which is what a search for the code has to find.
    ///
    /// Nothing when we have no use for the code, which is not the same as nothing being found.
    fn with_code(code: &str) -> impl Iterator<Item = Self> {
        Self::ALL
            .iter()
            .copied()
            .filter(move |value| value.code() == code)
    }

    /// The value, if its code by itself means another one.
    fn unsaid(self) -> Option<Self> {
        (Self::with_code(self.code()).next() != Some(self)).then_some(self)
    }
}

/// A value that is missing here does not compile.
macro_rules! codes {
    ($($list:ty { $($value:ident: $code:literal,)+ })+) => {$(
        impl Coded for $list {
            const ALL: &'static [Self] = &[$(Self::$value),+];

            fn code(self) -> &'static str {
                match self {
                    $(Self::$value => $code),+
                }
            }
        }
    )+};
}

codes! {
    AdministrativeGender {
        Female: "female",
        Male: "male",
        Other: "other",
        Unknown: "unknown",
    }
    AllergyCategory {
        Food: "food",
        Medication: "medication",
        Environment: "environment",
        Biologic: "biologic",
    }
    AllergyClinicalStatus {
        Active: "active",
        Inactive: "inactive",
        Resolved: "resolved",
    }
    AllergyCriticality {
        Low: "low",
        High: "high",
        UnableToAssess: "unable-to-assess",
    }
    AllergyType {
        Allergy: "allergy",
        Intolerance: "intolerance",
    }
    AppointmentStatus {
        Proposed: "proposed",
        Pending: "pending",
        Booked: "booked",
        Arrived: "arrived",
        CheckedIn: "checked-in",
        Roomed: "checked-in",
        InProgress: "checked-in",
        Fulfilled: "fulfilled",
        CheckedOut: "fulfilled",
        Cancelled: "cancelled",
        Noshow: "noshow",
        EnteredInError: "entered-in-error",
    }
    CarePlanIntent {
        Proposal: "proposal",
        Plan: "plan",
        Order: "order",
        Option: "option",
    }
    CarePlanStatus {
        Draft: "draft",
        Active: "active",
        OnHold: "on-hold",
        Revoked: "revoked",
        Completed: "completed",
        EnteredInError: "entered-in-error",
        Unknown: "unknown",
    }
    CareTeamStatus {
        Proposed: "proposed",
        Active: "active",
        Suspended: "suspended",
        Inactive: "inactive",
        EnteredInError: "entered-in-error",
    }
    ClaimStatus {
        Draft: "draft",
        Scrubbed: "draft",
        Submitted: "active",
        Acknowledged: "active",
        Rejected: "active",
        Denied: "active",
        Paid: "active",
        Partial: "active",
        Rebilled: "active",
        Void: "cancelled",
    }
    ConditionClinicalStatus {
        Active: "active",
        Recurrence: "recurrence",
        Relapse: "relapse",
        Inactive: "inactive",
        Remission: "remission",
        Resolved: "resolved",
    }
    ConditionVerificationStatus {
        Unconfirmed: "unconfirmed",
        Provisional: "provisional",
        Differential: "differential",
        Confirmed: "confirmed",
        Refuted: "refuted",
        EnteredInError: "entered-in-error",
    }
    CoverageStatus {
        Draft: "draft",
        Active: "active",
        Cancelled: "cancelled",
        EnteredInError: "entered-in-error",
    }
    DeviceStatus {
        Active: "active",
        Inactive: "inactive",
        EnteredInError: "entered-in-error",
        Unknown: "unknown",
    }
    DiagnosticReportStatus {
        Registered: "registered",
        Partial: "partial",
        Preliminary: "preliminary",
        Final: "final",
        Amended: "amended",
        Corrected: "corrected",
        Appended: "appended",
        Cancelled: "cancelled",
        EnteredInError: "entered-in-error",
    }
    DocumentStatus {
        Inbox: "current",
        Filed: "current",
        Superseded: "superseded",
        EnteredInError: "entered-in-error",
    }
    EncounterClass {
        Ambulatory: "AMB",
        Virtual: "VR",
        Home: "HH",
        Field: "FLD",
        Emergency: "EMER",
    }
    EncounterStatus {
        Planned: "planned",
        InProgress: "in-progress",
        OnHold: "onleave",
        Completed: "finished",
        Cancelled: "cancelled",
        EnteredInError: "entered-in-error",
    }
    FormStatus {
        Draft: "draft",
        Published: "active",
        Retired: "retired",
    }
    FormSubmissionStatus {
        InProgress: "in-progress",
        Completed: "completed",
        Signed: "completed",
        Amended: "amended",
        EnteredInError: "entered-in-error",
    }
    GoalAchievementStatus {
        InProgress: "in-progress",
        Improving: "improving",
        Worsening: "worsening",
        NoChange: "no-change",
        Achieved: "achieved",
        Sustaining: "sustaining",
        NotAchieved: "not-achieved",
        NoProgress: "no-progress",
        NotAttainable: "not-attainable",
    }
    GoalLifecycleStatus {
        Proposed: "proposed",
        Planned: "planned",
        Accepted: "accepted",
        Active: "active",
        OnHold: "on-hold",
        Completed: "completed",
        Cancelled: "cancelled",
        EnteredInError: "entered-in-error",
        Rejected: "rejected",
    }
    GoalPriority {
        High: "high-priority",
        Medium: "medium-priority",
        Low: "low-priority",
    }
    ImagingStudyStatus {
        Registered: "registered",
        Available: "available",
        EnteredInError: "entered-in-error",
    }
    ImmunizationStatus {
        Completed: "completed",
        NotDone: "not-done",
        EnteredInError: "entered-in-error",
    }
    MedicationRequestIntent {
        Proposal: "proposal",
        Plan: "plan",
        Order: "order",
        OriginalOrder: "original-order",
        Refill: "filler-order",
    }
    MedicationRequestStatus {
        Draft: "draft",
        Pended: "draft",
        Active: "active",
        Signed: "active",
        Transmitted: "active",
        OnHold: "on-hold",
        Cancelled: "cancelled",
        Completed: "completed",
        Stopped: "stopped",
        Error: "entered-in-error",
    }
    MedicationStatementStatus {
        Active: "active",
        Completed: "completed",
        EnteredInError: "entered-in-error",
        Intended: "intended",
        Stopped: "stopped",
        OnHold: "on-hold",
        NotTaken: "not-taken",
        Unknown: "unknown",
    }
    ObservationStatus {
        Registered: "registered",
        Preliminary: "preliminary",
        Final: "final",
        Amended: "amended",
        Corrected: "corrected",
        Cancelled: "cancelled",
        EnteredInError: "entered-in-error",
    }
    OrderPriority {
        Routine: "routine",
        Urgent: "urgent",
        Asap: "asap",
        Stat: "stat",
    }
    ProcedureStatus {
        Preparation: "preparation",
        InProgress: "in-progress",
        NotDone: "not-done",
        OnHold: "on-hold",
        Stopped: "stopped",
        Completed: "completed",
        EnteredInError: "entered-in-error",
        Unknown: "unknown",
    }
    ReactionSeverity {
        Mild: "mild",
        Moderate: "moderate",
        Severe: "severe",
    }
    SensitivityClass {
        Normal: "N",
        Restricted: "R",
        VeryRestricted: "V",
    }
    ServiceRequestIntent {
        Proposal: "proposal",
        Plan: "plan",
        Order: "order",
        OriginalOrder: "original-order",
        ReflexOrder: "reflex-order",
    }
    ServiceRequestStatus {
        Draft: "draft",
        Pended: "draft",
        Signed: "active",
        Transmitted: "active",
        InProgress: "active",
        Completed: "completed",
        Resulted: "completed",
        Cancelled: "revoked",
        EnteredInError: "entered-in-error",
    }
    SpecimenStatus {
        Available: "available",
        Unavailable: "unavailable",
        Unsatisfactory: "unsatisfactory",
        EnteredInError: "entered-in-error",
    }
    TaskPriority {
        Normal: "routine",
        Low: "routine",
        High: "urgent",
        Urgent: "stat",
    }
    TaskStatus {
        Open: "ready",
        InProgress: "in-progress",
        OnHold: "on-hold",
        Done: "completed",
        Cancelled: "cancelled",
        Expired: "cancelled",
    }
}
