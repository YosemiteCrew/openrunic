//! Which role is granted which tools.

use crate::Surface;

/// What one role is granted on one product.
#[derive(Clone, Copy, Debug)]
pub struct Grant {
    /// The product.
    pub surface: Surface,
    /// The role.
    pub role: &'static str,
    /// The tools, by id.
    pub tools: &'static [&'static str],
}

/// Everything that is granted. What is not in here is granted to nobody.
///
/// Writing a tool gives it to no one. Somebody has to add it here, to a role that has a reason to
/// have it. An administrator is not a clinician and holds nothing clinical: a role that reaches
/// everything would make this list a decoration.
pub const ALLOWLIST: &[Grant] = &[
    Grant {
        surface: Surface::Staff,
        role: "clinician",
        tools: &[
            "chart.search",
            "priorauth.assemblePacket",
            "authorisation.reviewEvidence",
            "inbox.classify",
            "appointments.findSlots",
            "appointments.propose",
            "documents.extractCandidates",
            "messages.draftReply",
            "referrals.reviewPreparation",
            "encounters.prepareBrief",
        ],
    },
    Grant {
        surface: Surface::Staff,
        role: "biller",
        tools: &[
            "chart.search",
            "denial.triage",
            "denial.draftAppeal",
            "denial.prepareAppealFromCase",
            "authorisation.reviewEvidence",
            "priorauth.assemblePacket",
            "priorauth.prepareFromCase",
            "coding.suggest",
        ],
    },
    Grant {
        surface: Surface::Staff,
        role: "front-desk",
        tools: &[
            "inbox.classify",
            "appointments.findSlots",
            "appointments.propose",
            "documents.extractCandidates",
        ],
    },
    Grant {
        surface: Surface::Staff,
        role: "admin",
        tools: &["forms.draftDefinition", "audit.query"],
    },
    // No practice starts with this role. One that makes it gets the audit query and nothing else,
    // so that question has an owner who is not the administrator.
    Grant {
        surface: Surface::Staff,
        role: "compliance",
        tools: &["audit.query"],
    },
    // The portal's assistant, which ADR-0006 decides. The list is short on purpose: each of these
    // gives back stored rows of the reader's own chart, with no grading, no measured value and no
    // clinician's words, because nobody is beside the reader to put them in context.
    Grant {
        surface: Surface::Patient,
        role: "patient-portal",
        tools: &["record.list", "visits.list", "bills.list"],
    },
];
