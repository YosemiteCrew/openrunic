//! The words of the audit trail, and the people who are named in it.

use std::collections::BTreeSet;

use maud::{Html, html};
use openrunic_api_core::Permission;
use openrunic_api_patients::path::PATIENTS;
use openrunic_api_patients::patients::PatientAnswer;
use openrunic_api_platform::audit::AuditEventAnswer;
use openrunic_api_platform::path;
use openrunic_api_platform::session::MeAnswer;
use openrunic_api_platform::users::{UserAnswer, UserQuery};
use openrunic_app_core::{Answer, Visit};
use openrunic_i18n::{Language, Message, message, say};
use openrunic_ui::{Badge, BadgeTone, Tag};
use serde::Serialize;
use uuid::Uuid;

use crate::users::name;

/// The names of what the API writes down by itself. The trail may hold any other action, and that one stands as the code
/// that it is: a name that is nearly right would be a wrong record.
pub(crate) const ACTIONS: [(&str, Message); 10] = [
    ("chart.access", message!("admin.auditAction.patientRead")),
    ("phi.read", message!("admin.auditAction.dataRead")),
    (
        "patient.updated",
        message!("admin.auditAction.patientUpdate"),
    ),
    (
        "export.created",
        message!("admin.auditAction.exportOrdered"),
    ),
    (
        "export.downloaded",
        message!("admin.auditAction.exportDownloaded"),
    ),
    ("audit.verified", message!("admin.auditAction.chainChecked")),
    (
        "chart.access.breakGlass",
        message!("admin.auditAction.breakglassRead"),
    ),
    (
        "chart.access.denied",
        message!("admin.auditAction.chartRefused"),
    ),
    (
        "breakGlass.denied",
        message!("admin.auditAction.breakglassRefused"),
    ),
    (
        "authorisation.denied",
        message!("admin.auditAction.notPermitted"),
    ),
];

/// The names of what stands in the trail of the demonstration and is never written by the API. It can be looked for only
/// where it is on the page: anywhere else the answer would be empty, and read as if it had not happened.
const OTHERS: [(&str, Message); 5] = [
    ("claim.submitted", message!("admin.auditAction.claimSubmit")),
    (
        "organisation.updated",
        message!("admin.auditAction.settingUpdate"),
    ),
    ("audit.exported", message!("admin.auditAction.exportRun")),
    (
        "session.created",
        message!("admin.auditAction.loginSuccess"),
    ),
    ("session.denied", message!("admin.auditAction.loginFailure")),
];

/// A change that is a signature or a submission. It is written down like any other, and only what the record was and what
/// it has become tell them apart.
struct Step {
    action: &'static str,
    was: &'static [&'static str],
    becomes: &'static str,
    word: Message,
}

/// An order whose report is taken back is signed again as well. Nobody has put their name to it then, so that is no step.
const STEPS: [Step; 3] = [
    Step {
        action: "note.updated",
        was: &["DRAFT", "AI_DRAFT_REVIEW", "UNSIGNED"],
        becomes: "SIGNED",
        word: message!("admin.auditAction.noteSign"),
    },
    Step {
        action: "order.updated",
        was: &["DRAFT", "PENDED"],
        becomes: "SIGNED",
        word: message!("admin.auditAction.orderSign"),
    },
    Step {
        action: "claim.updated",
        was: &["SCRUBBED"],
        becomes: "SUBMITTED",
        word: message!("admin.auditAction.claimSubmit"),
    },
];

/// What people may be there for, by the codes of HL7.
pub(crate) const PURPOSES: [(&str, Message); 5] = [
    ("TREAT", message!("admin.purposeOfUse.treatment")),
    ("HPAYMT", message!("admin.purposeOfUse.payment")),
    ("HOPERAT", message!("admin.purposeOfUse.operations")),
    ("HCOMPL", message!("admin.purposeOfUse.compliance")),
    ("HQUALIMP", message!("admin.purposeOfUse.quality")),
];

/// The word for a code, or the code when it has none.
pub(crate) fn word<'a, 'w>(
    t: Language,
    words: impl IntoIterator<Item = &'w (&'static str, Message)>,
    code: &'a str,
) -> &'a str {
    let word = words.into_iter().find(|(known, _)| *known == code);
    word.map_or(code, |(_, word)| t.text(*word))
}

/// Something that the trail says beside what every event has.
pub(crate) fn said<'a>(event: &'a AuditEventAnswer, about: &str) -> Option<&'a str> {
    event.metadata.as_ref()?.get(about)?.as_str()
}

/// What somebody did.
pub(crate) fn action(t: Language, event: &AuditEventAnswer) -> &str {
    // A note has a state, and everything else a status.
    let noted = |status, state| said(event, status).or_else(|| said(event, state));
    let was = noted("statusFrom", "stateFrom");
    let becomes = noted("statusTo", "stateTo");
    let is_it = |step: &&Step| {
        step.action == event.action
            && was.is_some_and(|was| step.was.contains(&was))
            && becomes == Some(step.becomes)
    };
    let step = STEPS.iter().find(is_it);
    step.map_or_else(|| name_of(t, &event.action), |step| t.text(step.word))
}

/// What an action is called where somebody looks for it. The API finds a signature with everything else that was changed,
/// so the code stands there as well as the word.
pub(crate) fn choice(t: Language, action: &str) -> String {
    let step = STEPS.iter().find(|step| step.action == action);
    step.map_or_else(
        || name_of(t, action).to_owned(),
        |step| format!("{action} ({})", t.text(step.word)),
    )
}

/// The name of an action, or its code when it has none.
fn name_of(t: Language, action: &str) -> &str {
    word(t, ACTIONS.iter().chain(&OTHERS), action)
}

/// Whether what somebody wanted was refused, or did not work.
pub(crate) fn failed(event: &AuditEventAnswer) -> bool {
    event.outcome != "success"
}

/// Whether it was about the chart of a patient, or of several. A look at a list is one event, and everybody who stood in
/// it is named beside it.
pub(crate) fn has_chart(event: &AuditEventAnswer) -> bool {
    let several = || event.metadata.as_ref()?.get("patientIds");
    event.patient_id.is_some() || several().is_some()
}

/// What was looked at or changed: what the trail calls it, or else what kind of record it is.
pub(crate) fn target(event: &AuditEventAnswer) -> &str {
    said(event, "label").unwrap_or(&event.target_type)
}

/// Whether it was a member of staff, a patient or a program.
pub(crate) fn actor_kind(t: Language, event: &AuditEventAnswer) -> &str {
    match event.actor_type.as_str() {
        "user" => say!(t, "admin.audit.actorType.user"),
        "patient" => say!(t, "admin.audit.actorType.patient"),
        "service" => say!(t, "admin.audit.actorType.service"),
        other => other,
    }
}

/// What somebody was there for. Emergency access stands out, because each one of them has to be looked at.
pub(crate) fn purpose(t: Language, event: &AuditEventAnswer) -> Html {
    html! {
        @match &event.purpose_of_use {
            _ if event.breakglass => (Badge {
                label: say!(t, "admin.audit.breakglass"),
                tone: BadgeTone::Danger,
                ..Badge::default()
            }),
            Some(code) => (Tag { label: word(t, &PURPOSES, code), ..Tag::default() }),
            None => span class="or-caption" { (say!(t, "common.notRecorded")) },
        }
    }
}

/// The patients with these identifiers.
#[derive(Serialize)]
struct These<'a> {
    ids: &'a [Uuid],
}

/// Who is named in the trail, as far as whoever looks may know them.
pub(crate) struct People {
    /// Everybody who works here, or nobody for somebody who may not see them.
    pub(crate) staff: Vec<UserAnswer>,
    /// Whether whoever looks may see patients at all.
    pub(crate) sees_patients: bool,
    patients: Vec<PatientAnswer>,
}

impl People {
    /// The staff, and the patients of these events and `patient`.
    ///
    /// Whoever may not see them is not asked about them, because the API writes down every refusal, and it would be in the
    /// very list that somebody looks at.
    pub(crate) async fn of(
        visit: &Visit,
        me: &MeAnswer,
        events: &[AuditEventAnswer],
        patient: Option<Uuid>,
    ) -> Answer<Self> {
        let may = |permission| me.permissions.contains(&permission);
        let mut people = Self {
            staff: Vec::new(),
            sees_patients: may(Permission::PatientRead),
            patients: Vec::new(),
        };
        if may(Permission::UserRead) {
            people.staff = visit.all(path::USERS, &UserQuery::default()).await?;
        }
        if people.sees_patients {
            let patients = events.iter().filter_map(|event| event.patient_id);
            let patients: BTreeSet<_> = patients.chain(patient).collect();
            let patients: Vec<_> = patients.into_iter().collect();
            // This is how many names one question may ask for. Unlike for the names beside a list of work, it matters when
            // they do not come: the page would say that whoever looks may not know them.
            for ids in patients.chunks(100) {
                people
                    .patients
                    .extend(visit.all(PATIENTS, &These { ids }).await?);
            }
        }
        Ok(people)
    }

    /// Who it was: what they were called then, or are called now, or else their identifier.
    pub(crate) fn actor(&self, event: &AuditEventAnswer) -> String {
        if let Some(name) = &event.actor_display {
            return name.clone();
        }
        let is_it = |user: &&UserAnswer| user.id.to_string() == event.actor_id;
        let user = self.staff.iter().find(is_it);
        user.map_or_else(|| event.actor_id.clone(), name)
    }

    /// The patient with this identifier, when whoever looks may see them.
    pub(crate) fn patient(&self, id: Option<Uuid>) -> Option<&PatientAnswer> {
        self.patients.iter().find(|patient| Some(patient.id) == id)
    }

    /// Whose chart it was, for somebody who may know, and otherwise why it does not say so.
    pub(crate) fn whose(
        &self,
        t: Language,
        event: &AuditEventAnswer,
    ) -> Result<&PatientAnswer, &'static str> {
        match event.patient_id {
            Some(_) => {
                let patient = self.patient(event.patient_id);
                patient.ok_or_else(|| say!(t, "admin.unavailable"))
            }
            None if has_chart(event) => Err(say!(t, "admin.audit.severalCharts")),
            None => Err(say!(t, "admin.audit.noChartContext")),
        }
    }
}
